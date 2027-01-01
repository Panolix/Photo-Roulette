//! Video preparation and frame streaming.
//!
//! Frames are decoded by the bundled or system `ffmpeg` binary and streamed as
//! RGBA images into egui. Audio is extracted once per video to a temporary
//! AAC/M4A (or WAV fallback) and played with `rodio`, giving clean
//! pause/resume/seek behavior on macOS, Windows and Linux without re-encoding
//! audio on every seek.

use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use eframe::egui::ColorImage;
use image::ImageReader;
use rodio::{Decoder, DeviceSinkBuilder, MixerDeviceSink, Player};

const FPS: u32 = 30;
const MAX_DIMENSION: u32 = 1920;
const FRAME_CHANNEL_CAPACITY: usize = 6;
const MAX_STDERR_BYTES: usize = 4096;

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);
static CUSTOM_FFMPEG: Mutex<Option<PathBuf>> = Mutex::new(None);
static SHUTDOWN: AtomicBool = AtomicBool::new(false);
static ACTIVE_PIDS: Mutex<Vec<u32>> = Mutex::new(Vec::new());
static IN_PROGRESS_TEMP_FILES: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());

fn is_cancelled(cancel: &AtomicBool) -> bool {
    cancel.load(Ordering::Relaxed) || SHUTDOWN.load(Ordering::Relaxed)
}

fn register_pid(pid: u32) {
    if let Ok(mut pids) = ACTIVE_PIDS.lock()
        && !pids.contains(&pid)
    {
        pids.push(pid);
    }
}

fn unregister_pid(pid: u32) {
    if let Ok(mut pids) = ACTIVE_PIDS.lock() {
        pids.retain(|item| *item != pid);
    }
}

fn kill_pid(pid: u32) {
    #[cfg(unix)]
    {
        let _ = Command::new("kill")
            .args(["-9", &pid.to_string()])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
    #[cfg(windows)]
    {
        let mut command = Command::new("taskkill");
        command
            .args(["/PID", &pid.to_string(), "/T", "/F"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        crate::platform::hide_console(&mut command);
        let _ = command.status();
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = pid;
    }
}

/// Stop any in-flight ffmpeg helpers and remove partial temp audio on app exit.
pub(crate) fn shutdown_all() {
    SHUTDOWN.store(true, Ordering::Relaxed);
    let pids: Vec<u32> = ACTIVE_PIDS
        .lock()
        .map(|mut pids| pids.drain(..).collect())
        .unwrap_or_default();
    for pid in pids {
        kill_pid(pid);
    }
    if let Ok(mut files) = IN_PROGRESS_TEMP_FILES.lock() {
        for path in files.drain(..) {
            let _ = fs::remove_file(path);
        }
    }
}

/// Shared temporary audio file that deletes itself once the last holder drops.
#[derive(Debug)]
pub struct TempAudio {
    pub path: PathBuf,
}

impl Drop for TempAudio {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

#[derive(Clone, Debug)]
pub struct VideoInfo {
    pub duration: Option<f64>,
    pub audio: Option<Arc<TempAudio>>,
}

pub enum VideoMessage {
    Ready(VideoInfo),
    Frame(ColorImage),
    End,
    Error(String),
}

pub struct VideoLoad {
    pub rx: Receiver<VideoMessage>,
    pub cancel: Arc<AtomicBool>,
}

pub struct AudioPlayer {
    // Keep the output stream alive for as long as the player exists.
    _stream: MixerDeviceSink,
    player: Player,
}

impl AudioPlayer {
    pub fn pause(&self) {
        self.player.pause();
    }

    pub fn resume(&self) {
        self.player.play();
    }

    pub fn set_volume(&self, volume: f32) {
        self.player.set_volume(perceptual_volume(volume));
    }

    pub fn position(&self) -> Duration {
        self.player.get_pos()
    }

    pub fn is_empty(&self) -> bool {
        self.player.empty()
    }
}

impl Drop for AudioPlayer {
    fn drop(&mut self) {
        self.player.stop();
    }
}

/// Square curve feels far more natural than linear gain on a UI volume slider.
pub fn perceptual_volume(volume: f32) -> f32 {
    let clamped = volume.clamp(0.0, 1.0);
    clamped * clamped
}

/// Start a background job that prepares a video and streams decoded frames.
///
/// Passing `cached_audio` and `cached_duration` skips re-transcoding audio and
/// re-probing duration during seek and replay.
pub fn start(
    path: PathBuf,
    start_offset: f64,
    cached_audio: Option<Arc<TempAudio>>,
    cached_duration: Option<f64>,
) -> Result<VideoLoad, String> {
    let (tx, rx) = sync_channel(FRAME_CHANNEL_CAPACITY);
    let cancel = Arc::new(AtomicBool::new(false));
    let thread_cancel = Arc::clone(&cancel);
    thread::Builder::new()
        .name("video-decode".to_owned())
        .spawn(move || {
            run(
                path,
                start_offset,
                cached_audio,
                cached_duration,
                thread_cancel,
                tx,
            )
        })
        .map_err(|error| format!("could not start video decoder: {error}"))?;
    Ok(VideoLoad { rx, cancel })
}

pub fn is_available() -> bool {
    find_ffmpeg().is_some()
}

fn run(
    path: PathBuf,
    start_offset: f64,
    cached_audio: Option<Arc<TempAudio>>,
    cached_duration: Option<f64>,
    cancel: Arc<AtomicBool>,
    tx: SyncSender<VideoMessage>,
) {
    let Some(ffmpeg) = ffmpeg() else {
        let _ = tx.send(VideoMessage::Error(format!(
            "Video playback needs ffmpeg. {}",
            install_hint()
        )));
        return;
    };

    if is_cancelled(&cancel) {
        return;
    }

    let (width, height, poster) = match extract_poster(&ffmpeg, &path, start_offset, &cancel) {
        Ok(value) => value,
        Err(error) => {
            if !is_cancelled(&cancel) {
                let _ = tx.send(VideoMessage::Error(error));
            }
            return;
        }
    };

    if is_cancelled(&cancel) {
        return;
    }

    // Extract the full audio track once so every seek/replay reuses it.
    let audio = cached_audio.or_else(|| {
        extract_audio(&ffmpeg, &path, &cancel)
            .map(|audio_path| Arc::new(TempAudio { path: audio_path }))
    });

    if is_cancelled(&cancel) {
        return;
    }

    let duration = cached_duration.or_else(|| probe_duration(&path));

    if is_cancelled(&cancel) {
        return;
    }

    let info = VideoInfo { duration, audio };

    let mut frame_child = match spawn_frame_decoder(&ffmpeg, &path, start_offset, width, height) {
        Ok(child) => child,
        Err(error) => {
            let _ = tx.send(VideoMessage::Error(error));
            return;
        }
    };
    let frame_pid = frame_child.id();
    register_pid(frame_pid);

    if tx.send(VideoMessage::Ready(info)).is_err() || tx.send(VideoMessage::Frame(poster)).is_err()
    {
        stop_child(&mut frame_child);
        unregister_pid(frame_pid);
        return;
    }

    let Some(mut stdout) = frame_child.stdout.take() else {
        stop_child(&mut frame_child);
        unregister_pid(frame_pid);
        let _ = tx.send(VideoMessage::Error(
            "Could not read frames from ffmpeg.".to_owned(),
        ));
        return;
    };

    // Drain stderr on a helper thread so ffmpeg can never block on a full pipe.
    let stderr_handle = frame_child.stderr.take().map(|mut stderr| {
        thread::Builder::new()
            .name("video-stderr".to_owned())
            .spawn(move || {
                let mut collected = Vec::new();
                let mut chunk = [0u8; 1024];
                while let Ok(read) = stderr.read(&mut chunk) {
                    if read == 0 {
                        break;
                    }
                    let room = MAX_STDERR_BYTES.saturating_sub(collected.len());
                    if room > 0 {
                        collected.extend_from_slice(&chunk[..read.min(room)]);
                    }
                }
                String::from_utf8_lossy(&collected).trim().to_owned()
            })
            .ok()
    });

    let frame_size = width.saturating_mul(height).saturating_mul(4);
    if frame_size == 0 {
        stop_child(&mut frame_child);
        unregister_pid(frame_pid);
        let _ = tx.send(VideoMessage::Error("Video has no video frames.".to_owned()));
        return;
    }

    let mut buffer = vec![0u8; frame_size];
    let mut first_raw_frame = true;
    let mut failed = None;
    let mut cancelled = false;

    loop {
        if is_cancelled(&cancel) {
            cancelled = true;
            break;
        }
        match read_frame(&mut stdout, &mut buffer) {
            Ok(true) => {
                // The poster is already frame zero; skip the duplicate raw frame.
                if first_raw_frame {
                    first_raw_frame = false;
                    continue;
                }

                let image = ColorImage::from_rgba_unmultiplied([width, height], &buffer);
                if tx.send(VideoMessage::Frame(image)).is_err() {
                    cancelled = true;
                    break;
                }
            }
            Ok(false) => break,
            Err(error) => {
                if is_cancelled(&cancel) {
                    cancelled = true;
                } else {
                    failed = Some(error);
                }
                break;
            }
        }
    }

    if cancelled {
        stop_child(&mut frame_child);
        unregister_pid(frame_pid);
        if let Some(Some(handle)) = stderr_handle {
            let _ = handle.join();
        }
        return;
    }

    let status = frame_child.wait().ok();
    unregister_pid(frame_pid);
    let stderr_text = stderr_handle
        .flatten()
        .and_then(|handle| handle.join().ok())
        .unwrap_or_default();

    if let Some(error) = failed {
        let detail = if stderr_text.is_empty() {
            error
        } else {
            format!(
                "{error} ({})",
                stderr_text.lines().next().unwrap_or(&stderr_text)
            )
        };
        let _ = tx.send(VideoMessage::Error(detail));
    } else if status.is_some_and(|status| !status.success()) {
        let detail = stderr_text
            .lines()
            .next()
            .unwrap_or("ffmpeg exited unexpectedly")
            .to_owned();
        let _ = tx.send(VideoMessage::Error(detail));
    } else {
        let _ = tx.send(VideoMessage::End);
    }
}

fn spawn_frame_decoder(
    ffmpeg: &Path,
    path: &Path,
    start_offset: f64,
    width: usize,
    height: usize,
) -> Result<Child, String> {
    let filter = format!("scale={width}:{height}:flags=lanczos,fps={FPS}");
    let mut command = ffmpeg_command(ffmpeg);
    command.args(["-v", "error", "-nostdin"]);
    if start_offset > 0.0 {
        command.arg("-ss").arg(format!("{start_offset:.3}"));
    }
    command
        .arg("-i")
        .arg(path)
        .arg("-map")
        .arg("0:v:0")
        .arg("-vf")
        .arg(filter)
        .arg("-an")
        .arg("-f")
        .arg("rawvideo")
        .arg("-pix_fmt")
        .arg("rgba")
        .arg("-")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| format!("ffmpeg could not start: {error}"))
}

fn extract_poster(
    ffmpeg: &Path,
    path: &Path,
    start_offset: f64,
    cancel: &AtomicBool,
) -> Result<(usize, usize, ColorImage), String> {
    let mut command = ffmpeg_command(ffmpeg);
    command.args(["-v", "error", "-nostdin"]);
    if start_offset > 0.0 {
        command.arg("-ss").arg(format!("{start_offset:.3}"));
    }
    let mut child = command
        .arg("-i")
        .arg(path)
        .arg("-map")
        .arg("0:v:0")
        .arg("-vf")
        .arg(format!(
            "scale=w='min({MAX_DIMENSION},iw)':h='min({MAX_DIMENSION},ih)':force_original_aspect_ratio=decrease:flags=lanczos"
        ))
        // BMP is dependency-free in FFmpeg builds that disable zlib.
        .args(["-frames:v", "1", "-f", "image2pipe", "-vcodec", "bmp", "-"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| format!("ffmpeg could not start: {error}"))?;
    let pid = child.id();
    register_pid(pid);

    let Some(mut stdout) = child.stdout.take() else {
        stop_child(&mut child);
        unregister_pid(pid);
        return Err("Could not capture ffmpeg output.".to_owned());
    };
    let Some(mut stderr) = child.stderr.take() else {
        stop_child(&mut child);
        unregister_pid(pid);
        return Err("Could not capture ffmpeg errors.".to_owned());
    };
    let stdout_handle = thread::spawn(move || {
        let mut bytes = Vec::new();
        let _ = stdout.read_to_end(&mut bytes);
        bytes
    });
    let stderr_handle = thread::spawn(move || {
        let mut bytes = Vec::new();
        let _ = stderr.read_to_end(&mut bytes);
        String::from_utf8_lossy(&bytes).trim().to_owned()
    });

    let status = loop {
        if is_cancelled(cancel) {
            stop_child(&mut child);
            unregister_pid(pid);
            let _ = stdout_handle.join();
            let _ = stderr_handle.join();
            return Err("cancelled".to_owned());
        }
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => thread::sleep(Duration::from_millis(15)),
            Err(error) => {
                stop_child(&mut child);
                unregister_pid(pid);
                let _ = stdout_handle.join();
                let _ = stderr_handle.join();
                return Err(format!("ffmpeg could not finish: {error}"));
            }
        }
    };
    unregister_pid(pid);
    let stdout_bytes = stdout_handle.join().unwrap_or_default();
    let stderr_text = stderr_handle.join().unwrap_or_default();

    if !status.success() {
        return Err(format!(
            "ffmpeg couldn't read this video: {}",
            stderr_text.lines().next().unwrap_or("unknown error")
        ));
    }
    if stdout_bytes.is_empty() {
        return Err("ffmpeg couldn't read this video: no poster frame".to_owned());
    }

    let image = ImageReader::new(std::io::Cursor::new(stdout_bytes))
        .with_guessed_format()
        .map_err(|error| format!("video frame error: {error}"))?
        .decode()
        .map_err(|error| format!("video frame error: {error}"))?
        .into_rgba8();

    let width = image.width() as usize;
    let height = image.height() as usize;
    let image = ColorImage::from_rgba_unmultiplied([width, height], image.as_raw());
    Ok((width, height, image))
}

fn has_audio_stream(ffmpeg: &Path, path: &Path) -> bool {
    let probe = ffprobe().or_else(|| {
        let name = if cfg!(windows) {
            "ffprobe.exe"
        } else {
            "ffprobe"
        };
        ffmpeg
            .parent()
            .map(|parent| parent.join(name))
            .filter(|candidate| candidate.is_file())
    });
    if let Some(probe) = probe {
        let output = ffmpeg_command(&probe)
            .args([
                "-v",
                "error",
                "-select_streams",
                "a:0",
                "-show_entries",
                "stream=index",
                "-of",
                "csv=p=0",
            ])
            .arg(path)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .output();
        if let Ok(output) = output
            && output.status.success()
        {
            return !String::from_utf8_lossy(&output.stdout).trim().is_empty();
        }
    }
    // Fallback: ffmpeg's stream summary on stderr mentions "Audio:".
    let output = ffmpeg_command(ffmpeg)
        .args(["-hide_banner", "-nostdin", "-i"])
        .arg(path)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .output();
    match output {
        Ok(output) => String::from_utf8_lossy(&output.stderr).contains("Audio:"),
        Err(_) => true,
    }
}

fn extract_audio(ffmpeg: &Path, path: &Path, cancel: &AtomicBool) -> Option<PathBuf> {
    if is_cancelled(cancel) || !has_audio_stream(ffmpeg, path) {
        return None;
    }
    // Prefer a small AAC/M4A track. It keeps hours-long videos from creating
    // gigantic temporary WAV files. Fall back to WAV if this ffmpeg build has
    // no AAC encoder.
    extract_audio_as(
        ffmpeg,
        path,
        "m4a",
        &[
            "-c:a",
            "aac",
            "-b:a",
            "160k",
            "-movflags",
            "+faststart",
            "-f",
            "mp4",
        ],
        256,
        cancel,
    )
    .or_else(|| {
        if is_cancelled(cancel) {
            return None;
        }
        extract_audio_as(ffmpeg, path, "wav", &["-c:a", "pcm_s16le"], 44, cancel)
    })
}

fn extract_audio_as(
    ffmpeg: &Path,
    path: &Path,
    extension: &str,
    codec_args: &[&str],
    minimum_size: u64,
    cancel: &AtomicBool,
) -> Option<PathBuf> {
    if is_cancelled(cancel) {
        return None;
    }
    let output = temp_file(extension);
    if let Ok(mut files) = IN_PROGRESS_TEMP_FILES.lock() {
        files.push(output.clone());
    }
    let mut child = match ffmpeg_command(ffmpeg)
        .args(["-v", "error", "-nostdin"])
        .arg("-i")
        .arg(path)
        .args(["-map", "0:a:0?", "-vn", "-ac", "2", "-ar", "44100"])
        .args(codec_args)
        .arg("-y")
        .arg(&output)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    {
        Ok(child) => child,
        Err(_) => {
            if let Ok(mut files) = IN_PROGRESS_TEMP_FILES.lock() {
                files.retain(|item| item != &output);
            }
            let _ = fs::remove_file(&output);
            return None;
        }
    };
    let pid = child.id();
    register_pid(pid);

    let mut success = false;
    loop {
        if is_cancelled(cancel) {
            stop_child(&mut child);
            break;
        }
        match child.try_wait() {
            Ok(Some(status)) => {
                success = status.success();
                break;
            }
            Ok(None) => thread::sleep(Duration::from_millis(15)),
            Err(_) => {
                stop_child(&mut child);
                break;
            }
        }
    }
    unregister_pid(pid);
    if let Ok(mut files) = IN_PROGRESS_TEMP_FILES.lock() {
        files.retain(|item| item != &output);
    }

    let ok = success
        && output
            .metadata()
            .is_ok_and(|metadata| metadata.len() > minimum_size);
    if ok && !is_cancelled(cancel) {
        Some(output)
    } else {
        let _ = fs::remove_file(output);
        None
    }
}

fn probe_duration(path: &Path) -> Option<f64> {
    let ffprobe = ffprobe()?;
    let output = ffmpeg_command(&ffprobe)
        .args([
            "-v",
            "error",
            "-show_entries",
            "format=duration",
            "-of",
            "default=noprint_wrappers=1:nokey=1",
        ])
        .arg(path)
        .output()
        .ok()?;

    if !output.status.success() {
        return None;
    }

    String::from_utf8_lossy(&output.stdout)
        .trim()
        .parse::<f64>()
        .ok()
        .filter(|duration| *duration > 0.0)
}

fn read_frame(stdout: &mut impl Read, buffer: &mut [u8]) -> Result<bool, String> {
    use std::io::ErrorKind;

    let mut filled = 0;
    while filled < buffer.len() {
        match stdout.read(&mut buffer[filled..]) {
            Ok(0) if filled == 0 => return Ok(false),
            Ok(0) => return Err("Video ended in the middle of a frame.".to_owned()),
            Ok(read) => filled += read,
            Err(error) if error.kind() == ErrorKind::Interrupted => continue,
            Err(error) => return Err(format!("Video frame read failed: {error}")),
        }
    }
    Ok(true)
}

pub fn play_audio(path: &Path, start_offset: f64, volume: f32) -> Option<AudioPlayer> {
    let mut stream = match DeviceSinkBuilder::open_default_sink() {
        Ok(stream) => stream,
        Err(error) => {
            eprintln!("Photo Roulette: audio output unavailable: {error}");
            return None;
        }
    };
    stream.log_on_drop(false);
    let player = Player::connect_new(stream.mixer());

    let file = match fs::File::open(path) {
        Ok(file) => file,
        Err(error) => {
            eprintln!("Photo Roulette: could not open audio: {error}");
            return None;
        }
    };
    let mut source = match Decoder::try_from(file) {
        Ok(source) => source,
        Err(error) => {
            eprintln!("Photo Roulette: could not decode audio: {error}");
            return None;
        }
    };

    if start_offset > 0.05 {
        use rodio::Source;
        if let Err(error) = source.try_seek(Duration::from_secs_f64(start_offset)) {
            eprintln!("Photo Roulette: could not seek audio to {start_offset:.2}s: {error}");
            return None;
        }
    }

    player.append(source);
    player.set_volume(perceptual_volume(volume));
    player.play();
    Some(AudioPlayer {
        _stream: stream,
        player,
    })
}

fn stop_child(child: &mut Child) {
    let _ = child.kill();
    let _ = child.wait();
}

fn temp_file(extension: &str) -> PathBuf {
    let unique = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    std::env::temp_dir().join(format!(
        "photo-roulette-audio-{}-{unique}.{extension}",
        std::process::id()
    ))
}

pub fn set_custom_ffmpeg(path: Option<PathBuf>) {
    if let Ok(mut custom) = CUSTOM_FFMPEG.lock() {
        *custom = path;
    }
}

pub fn custom_ffmpeg() -> Option<PathBuf> {
    CUSTOM_FFMPEG.lock().ok().and_then(|custom| custom.clone())
}

pub fn validate_ffmpeg(path: &Path) -> bool {
    ffmpeg_command(path)
        .arg("-version")
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .output()
        .is_ok_and(|output| {
            output.status.success()
                && String::from_utf8_lossy(&output.stdout).contains("ffmpeg version")
        })
}

pub fn install_hint() -> &'static str {
    #[cfg(target_os = "macos")]
    {
        "Install it with `brew install ffmpeg`, or locate it in the app."
    }
    #[cfg(target_os = "windows")]
    {
        "Install it with `winget install Gyan.FFmpeg`, or locate ffmpeg.exe in the app."
    }
    #[cfg(target_os = "linux")]
    {
        "Install it with your package manager (for example `sudo apt install ffmpeg`), or locate it in the app."
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    {
        "Install ffmpeg and make sure it is on PATH, or locate it in the app."
    }
}

pub fn find_ffmpeg() -> Option<PathBuf> {
    ffmpeg()
}

fn ffmpeg() -> Option<PathBuf> {
    find_binary("ffmpeg")
}

/// Spawn an ffmpeg/ffprobe binary, pointing the Linux loader at bundled
/// shared libraries when the build uses them.
pub(crate) fn ffmpeg_command(binary: &Path) -> Command {
    let mut command = Command::new(binary);

    #[cfg(target_os = "linux")]
    {
        if let Some(directory) = binary.parent() {
            let mut paths = vec![directory.to_path_buf(), directory.join("lib")];
            if let Some(existing) = std::env::var_os("LD_LIBRARY_PATH") {
                paths.extend(std::env::split_paths(&existing));
            }
            if let Ok(value) = std::env::join_paths(paths) {
                command.env("LD_LIBRARY_PATH", value);
            }
        }
    }

    crate::platform::hide_console(&mut command);
    command
}

fn ffprobe() -> Option<PathBuf> {
    if let Some(ffmpeg) = ffmpeg()
        && let Some(parent) = ffmpeg.parent()
    {
        let name = if cfg!(windows) {
            "ffprobe.exe"
        } else {
            "ffprobe"
        };
        let sibling = parent.join(name);
        if sibling.is_file() {
            return Some(sibling);
        }
    }
    find_binary("ffprobe")
}

fn find_binary(name: &str) -> Option<PathBuf> {
    if name == "ffmpeg" && std::env::var_os("PHOTO_ROULETTE_DISABLE_FFMPEG").is_some() {
        return None;
    }

    let file_name = if cfg!(windows) {
        format!("{name}.exe")
    } else {
        name.to_owned()
    };

    // An explicitly located ffmpeg always wins.
    if name == "ffmpeg"
        && let Some(custom) = custom_ffmpeg()
        && custom.is_file()
    {
        return Some(custom);
    }

    // A binary bundled next to the app wins over anything on PATH. The .deb
    // keeps its optional copy in /usr/lib/photo-roulette.
    if let Ok(current_exe) = std::env::current_exe()
        && let Some(directory) = current_exe.parent()
    {
        for candidate in [
            directory.join(&file_name),
            directory.join("ffmpeg").join(&file_name),
            directory.join("../lib/photo-roulette").join(&file_name),
        ] {
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }

    #[cfg(target_os = "macos")]
    for directory in ["/opt/homebrew/bin", "/usr/local/bin", "/usr/bin"] {
        let candidate = Path::new(directory).join(&file_name);
        if candidate.is_file() {
            return Some(candidate);
        }
    }

    #[cfg(target_os = "linux")]
    for directory in ["/usr/bin", "/usr/local/bin", "/opt/homebrew/bin"] {
        let candidate = Path::new(directory).join(&file_name);
        if candidate.is_file() {
            return Some(candidate);
        }
    }

    #[cfg(windows)]
    for directory in [r"C:\ffmpeg\bin", r"C:\Program Files\ffmpeg\bin"] {
        let candidate = Path::new(directory).join(&file_name);
        if candidate.is_file() {
            return Some(candidate);
        }
    }

    let path_var = std::env::var_os("PATH")?;
    for directory in std::env::split_paths(&path_var) {
        let candidate = directory.join(&file_name);
        if candidate.is_file() {
            return Some(candidate);
        }
    }

    None
}

#[cfg(test)]
mod tests {
    use super::{VideoInfo, VideoMessage, ffmpeg, perceptual_volume, start};
    use std::fs;
    use std::path::PathBuf;
    use std::process::Command;
    use std::sync::mpsc::RecvTimeoutError;
    use std::time::{Duration, Instant};

    fn fixture_dir(name: &str) -> PathBuf {
        let unique = super::TEMP_COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "photo-roulette-test-{}-{unique}-{name}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).expect("create fixture folder");
        path
    }

    #[test]
    fn perceptual_volume_is_monotonic_and_clamped() {
        assert_eq!(perceptual_volume(-1.0), 0.0);
        assert_eq!(perceptual_volume(0.0), 0.0);
        assert!((perceptual_volume(0.5) - 0.25).abs() < f32::EPSILON);
        assert_eq!(perceptual_volume(1.0), 1.0);
        assert_eq!(perceptual_volume(2.0), 1.0);
    }

    #[test]
    fn silent_video_skips_audio_extraction() {
        let Some(ffmpeg) = ffmpeg() else {
            eprintln!("skipping silent video test: ffmpeg is not installed");
            return;
        };
        let dir = fixture_dir("silent-video");
        let video = dir.join("silent.mp4");
        let status = Command::new(&ffmpeg)
            .args([
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                "testsrc=size=160x120:rate=30",
                "-t",
                "0.5",
                "-c:v",
                "mpeg4",
                "-pix_fmt",
                "yuv420p",
                "-an",
                "-y",
            ])
            .arg(&video)
            .status()
            .expect("run ffmpeg fixture");
        assert!(status.success(), "ffmpeg could not create the test video");

        let load = start(video, 0.0, None, None).expect("start silent decode");
        let deadline = Instant::now() + Duration::from_secs(20);
        let mut info = None;
        while Instant::now() < deadline {
            match load.rx.recv_timeout(Duration::from_secs(2)) {
                Ok(VideoMessage::Ready(ready)) => info = Some(ready),
                Ok(VideoMessage::Frame(_)) => break,
                Ok(VideoMessage::End) => break,
                Ok(VideoMessage::Error(error)) => panic!("silent video error: {error}"),
                Err(_) => break,
            }
        }
        let info = info.expect("silent video should still report Ready");
        assert!(
            info.audio.is_none(),
            "video with no audio stream should not extract audio"
        );
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn decodes_frames_and_prepares_cached_audio() {
        let Some(ffmpeg) = ffmpeg() else {
            eprintln!("skipping video pipeline test: ffmpeg is not installed");
            return;
        };

        let dir = fixture_dir("video-pipeline");
        let video = dir.join("clip.mp4");
        let status = Command::new(&ffmpeg)
            .args([
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                "testsrc=size=320x240:rate=30",
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=440:sample_rate=44100",
                "-t",
                "1.2",
                "-c:v",
                "mpeg4",
                "-q:v",
                "5",
                "-pix_fmt",
                "yuv420p",
                "-c:a",
                "aac",
                "-b:a",
                "96k",
                "-y",
            ])
            .arg(&video)
            .status()
            .expect("run ffmpeg fixture");
        assert!(status.success(), "ffmpeg could not create the test video");

        let load = start(video.clone(), 0.0, None, None).expect("start video decode");
        let mut info: Option<VideoInfo> = None;
        let mut poster_size = None;
        let mut saw_frame = false;
        let deadline = Instant::now() + Duration::from_secs(20);

        while Instant::now() < deadline {
            match load.rx.recv_timeout(Duration::from_secs(2)) {
                Ok(VideoMessage::Ready(ready)) => info = Some(ready),
                Ok(VideoMessage::Frame(frame)) => {
                    if poster_size.is_none() {
                        poster_size = Some(frame.resolution());
                    }
                    saw_frame = true;
                    break;
                }
                Ok(VideoMessage::End) => break,
                Ok(VideoMessage::Error(error)) => panic!("video pipeline error: {error}"),
                Err(RecvTimeoutError::Timeout) => break,
                Err(RecvTimeoutError::Disconnected) => break,
            }
        }

        assert!(saw_frame, "the decoder did not produce a frame");
        assert_eq!(
            poster_size,
            Some([320, 240]),
            "small videos should not be upscaled"
        );
        let info = info.expect("the decoder did not report video info");
        assert!(
            info.duration.is_some_and(|duration| duration > 0.5),
            "expected a duration near 1.2 seconds"
        );

        let audio = info.audio.expect("expected an extracted audio track");
        let audio_path = audio.path.clone();
        assert!(audio_path.is_file(), "audio file should exist");
        assert!(
            audio_path
                .metadata()
                .is_ok_and(|metadata| metadata.len() > 1024),
            "audio file should not be empty"
        );

        // Verify `rodio`'s decoder can seek directly inside the extracted audio
        // before appending to the output player (zero race, zero re-encoding).
        {
            use rodio::{Decoder, Source};
            let file = fs::File::open(&audio_path).expect("open extracted audio");
            let mut decoder = Decoder::try_from(file).expect("decode extracted audio");
            decoder
                .try_seek(Duration::from_secs_f64(0.5))
                .expect("seek extracted audio");
        }

        // Seeking reuses the exact same cached audio file without re-extracting.
        let seek_load =
            start(video, 0.5, Some(audio.clone()), info.duration).expect("start seek decode");
        let mut seek_info = None;
        while Instant::now() < deadline {
            match seek_load.rx.recv_timeout(Duration::from_secs(2)) {
                Ok(VideoMessage::Ready(ready)) => {
                    seek_info = Some(ready);
                    break;
                }
                Ok(VideoMessage::Error(error)) => panic!("seek pipeline error: {error}"),
                Err(_) => break,
                _ => {}
            }
        }
        let seek_audio = seek_info
            .and_then(|i| i.audio)
            .expect("expected cached audio on seek");
        assert_eq!(seek_audio.path, audio_path);

        drop(seek_audio);
        drop(audio);
        drop(load);
        drop(seek_load);
        assert!(
            !audio_path.exists(),
            "temp audio should be deleted when last holder drops"
        );
        let _ = fs::remove_dir_all(dir);
    }
}
