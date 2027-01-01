//! Finding photos and videos on disk and turning images into pixels.

use std::collections::HashSet;
use std::fmt;
use std::fs;
use std::io::BufReader;
use std::path::{Path, PathBuf};
use std::sync::Arc;
#[cfg(target_os = "macos")]
use std::sync::Mutex;
#[cfg(target_os = "macos")]
use std::sync::atomic::AtomicU64;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;

use eframe::egui::ColorImage;
use image::codecs::gif::GifDecoder;
use image::codecs::webp::WebPDecoder;
use image::metadata::Orientation;
use image::{AnimationDecoder, DynamicImage, ImageDecoder, ImageReader};

/// Photos larger than this are scaled down before they are uploaded as a
/// texture. It keeps huge camera files from eating a silly amount of VRAM.
const MAX_TEXTURE_DIMENSION: u32 = 3000;

/// Keep animated GIF/WebP memory usage bounded on huge loops.
const MAX_ANIMATION_DIMENSION: u32 = 1280;
const MAX_ANIMATION_FRAMES: usize = 180;
const MAX_ANIMATION_BYTES: usize = 128 * 1024 * 1024;
const MIN_FRAME_DELAY_MS: u64 = 20;

/// Maximum folder depth to walk while looking for pictures.
const MAX_SCAN_DEPTH: usize = 12;

const IMAGE_EXTENSIONS: &[&str] = &[
    "jpg", "jpeg", "jpe", "jfif", "png", "gif", "webp", "bmp", "tif", "tiff", "ico", "tga", "qoi",
    "hdr", "exr", "avif", "heic", "heif",
];

const VIDEO_EXTENSIONS: &[&str] = &[
    "mp4", "m4v", "mov", "wmv", "avi", "mkv", "webm", "flv", "mpg", "mpeg", "3gp", "3g2", "ts",
    "mts", "m2ts", "ogv", "vob",
];

pub struct AnimationFrame {
    pub image: Arc<ColorImage>,
    pub delay: Duration,
}

pub struct LoadedPhoto {
    pub image: Arc<ColorImage>,
    pub animation: Option<Vec<AnimationFrame>>,
    pub ambient_color: Option<eframe::egui::Color32>,
}

#[derive(Debug)]
pub struct MediaLibrary {
    pub media: Vec<PathBuf>,
    pub skipped: usize,
    pub skipped_transcoded: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ScanError {
    Cancelled,
    Message(String),
}

impl fmt::Display for ScanError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Cancelled => formatter.write_str("Scan cancelled."),
            Self::Message(message) => formatter.write_str(message),
        }
    }
}

/// Scan folders (recursively) and media files into a de-duplicated library.
#[cfg(test)]
pub fn collect_media(roots: &[PathBuf]) -> Result<MediaLibrary, String> {
    let cancel = AtomicBool::new(false);
    let progress = AtomicUsize::new(0);
    collect_media_interruptible(roots, &cancel, &progress).map_err(|error| error.to_string())
}

/// Interruptible scan used by the UI so huge folders never freeze the window.
pub fn collect_media_interruptible(
    roots: &[PathBuf],
    cancel: &AtomicBool,
    progress: &AtomicUsize,
) -> Result<MediaLibrary, ScanError> {
    let mut found = Vec::new();
    let mut skipped = 0usize;
    let mut skipped_transcoded = 0usize;
    let mut root_exists = false;

    for root in roots {
        if cancel.load(Ordering::Relaxed) {
            return Err(ScanError::Cancelled);
        }
        if root.exists() {
            root_exists = true;
        }

        if root.is_dir() {
            walk(
                root,
                0,
                &mut found,
                &mut skipped,
                &mut skipped_transcoded,
                cancel,
                progress,
            );
        } else if root.is_file() && is_media_file(root) {
            if is_readable_media(root) {
                found.push(root.clone());
                progress.store(found.len(), Ordering::Relaxed);
            } else {
                skipped += 1;
                if needs_transcode(root) {
                    skipped_transcoded += 1;
                }
            }
        }
    }

    if cancel.load(Ordering::Relaxed) {
        return Err(ScanError::Cancelled);
    }

    if !root_exists {
        return Err(ScanError::Message(
            "That folder doesn't exist, or it can't be opened.".to_owned(),
        ));
    }

    let mut seen = HashSet::new();
    let mut media = Vec::new();
    for path in found {
        let key = fs::canonicalize(&path).unwrap_or_else(|_| path.clone());
        if seen.insert(key.clone()) {
            media.push(key);
        }
    }
    media.sort();

    if media.is_empty() {
        return Err(ScanError::Message(if skipped > 0 {
            "Found some media files, but couldn't read any of them.".to_owned()
        } else {
            "No photos or videos found. Pick a folder with JPG, PNG, HEIC, WebP, or video files."
                .to_owned()
        }));
    }

    Ok(MediaLibrary {
        media,
        skipped,
        skipped_transcoded,
    })
}

/// Decode a photo (including EXIF rotation and animated GIF/WebP) and scale it
/// down for display.
pub fn load_photo(path: &Path) -> Result<LoadedPhoto, String> {
    if needs_transcode(path) {
        #[cfg(target_os = "macos")]
        {
            let png = convert_with_sips(path)?;
            let result = decode_image(&png);
            remove_sips_temp(&png);
            return result;
        }

        #[cfg(not(target_os = "macos"))]
        {
            return decode_with_ffmpeg(path);
        }
    }

    if let Some(animated) = try_load_animation(path) {
        return Ok(animated);
    }

    decode_image(path)
}

pub fn is_image_file(path: &Path) -> bool {
    extension_is_in(path, IMAGE_EXTENSIONS)
}

pub fn is_video_file(path: &Path) -> bool {
    extension_is_in(path, VIDEO_EXTENSIONS)
}

fn is_media_file(path: &Path) -> bool {
    is_image_file(path) || is_video_file(path)
}

fn extension_is_in(path: &Path, extensions: &[&str]) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| {
            extensions
                .iter()
                .any(|known| extension.eq_ignore_ascii_case(known))
        })
}

/// Formats decoded through macOS ImageIO or ffmpeg instead of the image crate.
fn needs_transcode(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| {
            extension.eq_ignore_ascii_case("heic")
                || extension.eq_ignore_ascii_case("heif")
                || extension.eq_ignore_ascii_case("avif")
        })
}

fn try_load_animation(path: &Path) -> Option<LoadedPhoto> {
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    let file = fs::File::open(path).ok()?;
    let reader = BufReader::new(file);

    let frames = match ext.as_str() {
        "gif" => {
            let decoder = GifDecoder::new(reader).ok()?;
            collect_animation_frames(decoder.into_frames(), Orientation::NoTransforms)?
        }
        "webp" => {
            let mut decoder = WebPDecoder::new(reader).ok()?;
            if !decoder.has_animation() {
                return None;
            }
            let orientation = decoder
                .orientation()
                .ok()
                .unwrap_or(Orientation::NoTransforms);
            collect_animation_frames(decoder.into_frames(), orientation)?
        }
        _ => return None,
    };

    if frames.len() <= 1 {
        return None;
    }

    let first = Arc::clone(&frames[0].image);
    let ambient_color = sample_ambient_color(&first);
    Some(LoadedPhoto {
        image: first,
        animation: Some(frames),
        ambient_color,
    })
}

fn collect_animation_frames<'a>(
    frames: image::Frames<'a>,
    orientation: Orientation,
) -> Option<Vec<AnimationFrame>> {
    let mut out = Vec::new();
    let mut total_bytes = 0usize;

    for frame_result in frames {
        if out.len() >= MAX_ANIMATION_FRAMES {
            break;
        }
        let frame = frame_result.ok()?;
        let delay_dur: Duration = frame.delay().into();
        let delay = if delay_dur.as_millis() < MIN_FRAME_DELAY_MS as u128 {
            Duration::from_millis(100)
        } else {
            delay_dur
        };

        let rgba = frame.into_buffer();
        let mut dyn_img = DynamicImage::ImageRgba8(rgba);
        if orientation != Orientation::NoTransforms {
            dyn_img.apply_orientation(orientation);
        }
        let dyn_img = if dyn_img.width().max(dyn_img.height()) > MAX_ANIMATION_DIMENSION {
            dyn_img.thumbnail(MAX_ANIMATION_DIMENSION, MAX_ANIMATION_DIMENSION)
        } else {
            dyn_img
        };
        let rgba = dyn_img.into_rgba8();
        let frame_bytes = rgba.as_raw().len();
        if total_bytes.saturating_add(frame_bytes) > MAX_ANIMATION_BYTES {
            break;
        }
        total_bytes = total_bytes.saturating_add(frame_bytes);
        let size = [rgba.width() as usize, rgba.height() as usize];
        out.push(AnimationFrame {
            image: Arc::new(ColorImage::from_rgba_unmultiplied(size, rgba.as_raw())),
            delay,
        });
    }

    if out.len() > 1 { Some(out) } else { None }
}

fn walk(
    dir: &Path,
    depth: usize,
    found: &mut Vec<PathBuf>,
    skipped: &mut usize,
    skipped_transcoded: &mut usize,
    cancel: &AtomicBool,
    progress: &AtomicUsize,
) {
    if depth > MAX_SCAN_DEPTH || cancel.load(Ordering::Relaxed) {
        return;
    }

    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };

    for entry in entries.flatten() {
        if cancel.load(Ordering::Relaxed) {
            return;
        }
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name.starts_with('.') {
            continue;
        }

        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        let path = entry.path();

        if file_type.is_dir() {
            let lower = name.to_ascii_lowercase();
            if lower.ends_with(".photoslibrary")
                || lower.ends_with(".app")
                || lower.ends_with(".bundle")
            {
                continue;
            }
            walk(
                &path,
                depth + 1,
                found,
                skipped,
                skipped_transcoded,
                cancel,
                progress,
            );
        } else if file_type.is_file() && is_media_file(&path) {
            if is_readable_media(&path) {
                found.push(path);
                progress.store(found.len(), Ordering::Relaxed);
            } else {
                *skipped += 1;
                if needs_transcode(&path) {
                    *skipped_transcoded += 1;
                }
            }
        }
    }
}

fn is_readable_media(path: &Path) -> bool {
    if is_video_file(path) {
        return path.metadata().is_ok_and(|metadata| metadata.len() > 0);
    }

    // HEIC/HEIF and AVIF go through ImageIO on macOS or ffmpeg elsewhere, so
    // the image crate can't inspect them here. Trust the extension and let the
    // loader deal with any errors.
    if needs_transcode(path) {
        #[cfg(target_os = "macos")]
        {
            return path.metadata().is_ok_and(|metadata| metadata.len() > 0);
        }
        #[cfg(not(target_os = "macos"))]
        {
            return crate::video::is_available()
                && path.metadata().is_ok_and(|metadata| metadata.len() > 0);
        }
    }

    let Ok(reader) = ImageReader::open(path) else {
        return false;
    };
    let Ok(reader) = reader.with_guessed_format() else {
        return false;
    };
    reader.into_dimensions().is_ok()
}

fn decode_image(path: &Path) -> Result<LoadedPhoto, String> {
    if path.metadata().is_ok_and(|metadata| metadata.len() == 0) {
        return Err("file is empty".to_owned());
    }

    let reader = ImageReader::open(path)
        .map_err(|error| error.to_string())?
        .with_guessed_format()
        .map_err(|error| error.to_string())?;

    let mut decoder = reader.into_decoder().map_err(|error| error.to_string())?;

    let orientation = decoder.orientation().unwrap_or(Orientation::NoTransforms);

    let mut image = DynamicImage::from_decoder(decoder).map_err(|error| error.to_string())?;
    image.apply_orientation(orientation);
    finish_image(image)
}

fn finish_image(image: DynamicImage) -> Result<LoadedPhoto, String> {
    if image.width() == 0 || image.height() == 0 {
        return Err("image has no pixels".to_owned());
    }

    let image = if image.width().max(image.height()) > MAX_TEXTURE_DIMENSION {
        image.thumbnail(MAX_TEXTURE_DIMENSION, MAX_TEXTURE_DIMENSION)
    } else {
        image
    };

    let rgba = image.to_rgba8();
    let size = [rgba.width() as usize, rgba.height() as usize];
    let image = ColorImage::from_rgba_unmultiplied(size, rgba.as_raw());
    let ambient_color = sample_ambient_color(&image);

    Ok(LoadedPhoto {
        image: Arc::new(image),
        animation: None,
        ambient_color,
    })
}

/// Fast grid sample of a photo's dominant hue for a subtle ambient stage edge tint.
pub fn sample_ambient_color(image: &ColorImage) -> Option<eframe::egui::Color32> {
    let [w, h] = image.resolution();
    if w == 0 || h == 0 {
        return None;
    }
    let pixels = image.pixels();
    let cols = 16usize.min(w);
    let rows = 12usize.min(h);
    let mut r_sum = 0.0f32;
    let mut g_sum = 0.0f32;
    let mut b_sum = 0.0f32;
    let mut weight_sum = 0.0f32;

    for row in 0..rows {
        let y = (row * h) / rows;
        for col in 0..cols {
            let x = (col * w) / cols;
            let px = pixels[y * w + x];
            if px.a() < 180 {
                continue;
            }
            let r = px.r() as f32 / 255.0;
            let g = px.g() as f32 / 255.0;
            let b = px.b() as f32 / 255.0;
            let max = r.max(g).max(b);
            let min = r.min(g).min(b);
            let sat = if max > 0.01 { (max - min) / max } else { 0.0 };
            let lum = 0.2126_f32 * r + 0.7152_f32 * g + 0.0722_f32 * b;
            // Favor mid-brightness, more colorful pixels so borders don't turn muddy gray.
            let mid_bias = (1.0_f32 - (lum - 0.5_f32).abs() * 1.6_f32).max(0.15_f32);
            let weight = mid_bias * (0.25_f32 + sat * 1.5_f32);
            r_sum += r * weight;
            g_sum += g * weight;
            b_sum += b * weight;
            weight_sum += weight;
        }
    }

    if weight_sum <= 0.0 {
        return None;
    }
    let avg_r = (r_sum / weight_sum).clamp(0.0, 1.0);
    let avg_g = (g_sum / weight_sum).clamp(0.0, 1.0);
    let avg_b = (b_sum / weight_sum).clamp(0.0, 1.0);
    // Keep the tint refined and slightly luminous against dark obsidian #121218.
    let peak = avg_r.max(avg_g).max(avg_b).max(0.001);
    let lift = (0.72 / peak).clamp(0.75, 1.45);
    Some(eframe::egui::Color32::from_rgb(
        (avg_r * lift * 255.0).clamp(24.0, 235.0) as u8,
        (avg_g * lift * 255.0).clamp(24.0, 235.0) as u8,
        (avg_b * lift * 255.0).clamp(24.0, 235.0) as u8,
    ))
}

#[cfg(not(target_os = "macos"))]
fn decode_with_ffmpeg(path: &Path) -> Result<LoadedPhoto, String> {
    use std::process::Stdio;

    let Some(ffmpeg) = crate::video::find_ffmpeg() else {
        return Err(
            "HEIC/AVIF on this platform needs ffmpeg. Install it, then reopen the folder."
                .to_owned(),
        );
    };

    let scale_filter = format!(
        "scale=w='min({MAX_TEXTURE_DIMENSION},iw)':h='min({MAX_TEXTURE_DIMENSION},ih)':force_original_aspect_ratio=decrease:flags=lanczos"
    );
    let output = crate::video::ffmpeg_command(&ffmpeg)
        .args(["-v", "error", "-nostdin", "-i"])
        .arg(path)
        .args([
            "-frames:v",
            "1",
            "-vf",
            &scale_filter,
            "-f",
            "image2pipe",
            "-vcodec",
            "bmp",
            "-",
        ])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .map_err(|error| format!("ffmpeg could not start: {error}"))?;

    if !output.status.success() || output.stdout.is_empty() {
        let message = String::from_utf8_lossy(&output.stderr);
        return Err(format!(
            "ffmpeg couldn't decode this photo: {}",
            message.trim().lines().next().unwrap_or("unknown error")
        ));
    }

    let image = image::load_from_memory(&output.stdout)
        .map_err(|error| format!("ffmpeg output wasn't a readable image: {error}"))?;
    finish_image(image)
}

#[cfg(target_os = "macos")]
static SIPS_TEMP_FILES: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());

#[cfg(target_os = "macos")]
fn remove_sips_temp(path: &Path) {
    let _ = fs::remove_file(path);
    if let Ok(mut files) = SIPS_TEMP_FILES.lock() {
        files.retain(|item| item != path);
    }
}

/// Best-effort cleanup of any in-flight temporary conversions on app exit.
pub(crate) fn cleanup_temp_files() {
    #[cfg(target_os = "macos")]
    if let Ok(mut files) = SIPS_TEMP_FILES.lock() {
        for path in files.drain(..) {
            let _ = fs::remove_file(path);
        }
    }
}

#[cfg(target_os = "macos")]
fn convert_with_sips(path: &Path) -> Result<PathBuf, String> {
    static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

    let unique = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    let output = std::env::temp_dir().join(format!(
        "photo-roulette-{}-{unique}.png",
        std::process::id()
    ));
    let _ = fs::remove_file(&output);
    if let Ok(mut files) = SIPS_TEMP_FILES.lock() {
        files.push(output.clone());
    }

    let result = std::process::Command::new("sips")
        .args([
            "-s",
            "format",
            "png",
            "-Z",
            &MAX_TEXTURE_DIMENSION.to_string(),
        ])
        .arg(path)
        .arg("--out")
        .arg(&output)
        .output()
        .map_err(|error| {
            remove_sips_temp(&output);
            format!("could not run sips: {error}")
        })?;

    if !result.status.success() || !output.is_file() {
        remove_sips_temp(&output);
        let message = String::from_utf8_lossy(&result.stderr);
        let message = message.trim();
        return Err(if message.is_empty() {
            "macOS ImageIO couldn't convert this photo".to_owned()
        } else {
            format!("macOS ImageIO couldn't convert this photo: {message}")
        });
    }

    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::{
        ScanError, collect_media, collect_media_interruptible, is_image_file, is_video_file,
        load_photo,
    };
    use image::codecs::gif::GifEncoder;
    use image::{Delay, Frame, Rgba, RgbaImage};
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicBool, AtomicUsize};
    use std::time::{Duration, SystemTime, UNIX_EPOCH};

    #[test]
    fn recognizes_common_photo_extensions() {
        for name in [
            "a.jpg", "b.JPEG", "c.HEIC", "d.png", "e.webp", "f.gif", "g.tiff", "h.avif",
        ] {
            assert!(is_image_file(Path::new(name)), "{name} should be a photo");
        }
    }

    #[test]
    fn ignores_non_photos() {
        for name in ["a.txt", "b.mp4", "c.pdf", "d", "e.psd", "f.cr2"] {
            assert!(!is_image_file(Path::new(name)), "{name} should not match");
        }
    }

    #[test]
    fn recognizes_common_video_extensions() {
        for name in [
            "a.mp4", "b.MOV", "c.m4v", "d.wmv", "e.avi", "f.mkv", "g.webm", "h.3gp",
        ] {
            assert!(is_video_file(Path::new(name)), "{name} should be a video");
        }
        for name in ["a.jpg", "b.txt", "c.mov.png", "d"] {
            assert!(!is_video_file(Path::new(name)), "{name} should not match");
        }
    }

    #[test]
    fn scans_nested_folders_and_skips_junk() {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock should be sane")
            .as_nanos();
        let root = std::env::temp_dir().join(format!(
            "photo-roulette-test-{}-{stamp}",
            std::process::id()
        ));
        let nested = root.join("nested");
        std::fs::create_dir_all(&nested).expect("create test folder");

        let image = image::RgbImage::from_pixel(8, 8, image::Rgb([255, 0, 100]));
        image.save(root.join("one.png")).expect("save png");
        image.save(nested.join("two.jpg")).expect("save jpg");
        std::fs::write(root.join("clip.mp4"), b"not really a video").expect("write video");
        std::fs::write(root.join("notes.txt"), "not a photo").expect("write text");
        std::fs::write(root.join("broken.jpg"), "not a jpeg").expect("write broken jpg");

        let library = collect_media(&[PathBuf::from(&root)]).expect("folder should scan");

        assert_eq!(library.media.len(), 3);
        assert_eq!(library.skipped, 1);
        assert!(library.media.iter().any(|path| path.ends_with("two.jpg")));
        assert!(library.media.iter().any(|path| path.ends_with("clip.mp4")));

        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn cancellation_stops_a_scan() {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock should be sane")
            .as_nanos();
        let root = std::env::temp_dir().join(format!(
            "photo-roulette-cancel-{}-{stamp}",
            std::process::id()
        ));
        std::fs::create_dir_all(&root).expect("create test folder");
        let image = image::RgbImage::from_pixel(8, 8, image::Rgb([255, 0, 100]));
        image.save(root.join("one.png")).expect("save png");

        let cancel = AtomicBool::new(true);
        let progress = AtomicUsize::new(0);
        let result = collect_media_interruptible(std::slice::from_ref(&root), &cancel, &progress);
        assert_eq!(result.unwrap_err(), ScanError::Cancelled);

        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn progress_counts_found_media() {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock should be sane")
            .as_nanos();
        let root = std::env::temp_dir().join(format!(
            "photo-roulette-progress-{}-{stamp}",
            std::process::id()
        ));
        let nested = root.join("nested");
        std::fs::create_dir_all(&nested).expect("create test folder");
        let image = image::RgbImage::from_pixel(8, 8, image::Rgb([0, 200, 100]));
        image.save(root.join("one.png")).expect("save png");
        image.save(nested.join("two.png")).expect("save png");

        let cancel = AtomicBool::new(false);
        let progress = AtomicUsize::new(0);
        let library = collect_media_interruptible(std::slice::from_ref(&root), &cancel, &progress)
            .expect("folder should scan");

        assert_eq!(library.media.len(), 2);
        assert_eq!(progress.load(std::sync::atomic::Ordering::Relaxed), 2);

        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn reads_mismatched_extension_by_content_sniffing() {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock should be sane")
            .as_nanos();
        let root = std::env::temp_dir().join(format!(
            "photo-roulette-sniff-{}-{stamp}",
            std::process::id()
        ));
        std::fs::create_dir_all(&root).expect("create test folder");
        let image = image::RgbImage::from_pixel(8, 8, image::Rgb([12, 200, 99]));
        // PNG bytes intentionally saved with a .jpg extension.
        image.save(root.join("actually_png.jpg")).expect("save png");
        let library = collect_media(std::slice::from_ref(&root)).expect("folder should scan");
        assert_eq!(library.media.len(), 1);
        assert!(load_photo(&library.media[0]).is_ok());
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn decodes_animated_gif_frames() {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock should be sane")
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "photo-roulette-anim-{}-{stamp}.gif",
            std::process::id()
        ));
        {
            let file = std::fs::File::create(&path).expect("create gif");
            let mut encoder = GifEncoder::new(file);
            let frame1 = Frame::from_parts(
                RgbaImage::from_pixel(8, 8, Rgba([255, 0, 0, 255])),
                0,
                0,
                Delay::from_saturating_duration(Duration::from_millis(80)),
            );
            let frame2 = Frame::from_parts(
                RgbaImage::from_pixel(8, 8, Rgba([0, 255, 0, 255])),
                0,
                0,
                Delay::from_saturating_duration(Duration::from_millis(120)),
            );
            encoder
                .encode_frames([frame1, frame2])
                .expect("encode animated gif");
        }

        let loaded = load_photo(&path).expect("load animated gif");
        let frames = loaded.animation.expect("expected animation frames");
        assert_eq!(frames.len(), 2);
        assert_eq!(frames[0].delay, Duration::from_millis(80));
        assert_eq!(frames[1].delay, Duration::from_millis(120));

        let _ = std::fs::remove_file(path);
    }
}
