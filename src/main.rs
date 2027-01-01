#![cfg_attr(all(not(debug_assertions), not(test)), windows_subsystem = "windows")]

mod cli;
mod deck;
mod dialogs;
mod history;
mod loader;
mod platform;
mod player;
mod settings;
mod theme;
mod video;
mod widgets;

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};
use std::time::{Duration, Instant};

use eframe::egui::{
    self, Align, Align2, CornerRadius, Layout, Margin, RichText, Sense, Stroke, StrokeKind, pos2,
    vec2,
};

use cli::CliAction;
use deck::Round;
use dialogs::{FfmpegDialogAction, Notice, NoticeKind, OptionsAction};
use history::History;
use loader::LoadedPhoto;
use player::{
    AnimationState, CurrentPhoto, CurrentVideo, LoadIntent, MediaOverlayOpts, PendingLoad,
    PendingVideo, VideoAction, draw_photo, draw_video,
};
use settings::{MediaFilter, SavedRound, Settings};
use theme::{ACCENT, BG, BORDER, CARD, GOOD, MUTED, TEXT};
use widgets::{
    IconKind, display_name, draw_empty, draw_loading, draw_scanning, icon_ghost_button,
    options_pill_button, primary_button_with_hint, recent_chip_button, secondary_button,
};

/// A little bit of suspense is half the fun.
const MIN_SUSPENSE: Duration = Duration::from_millis(720);
/// How long the floating Z Undo chip stays available after skipping an item.
const UNDO_SKIP_TIMEOUT: Duration = Duration::from_secs(10);
/// Idle duration before top/bottom bars hide automatically in fullscreen.
const FULLSCREEN_CHROME_IDLE: Duration = Duration::from_millis(2500);

struct PreloadedPhoto {
    path: PathBuf,
    generation: u64,
    loaded: LoadedPhoto,
}

struct LastSkipped {
    path: PathBuf,
    name: String,
    prev_round: Option<Round>,
    prev_history: History,
    prev_last_shown: Option<PathBuf>,
    prev_library: Vec<PathBuf>,
    expires_at: Instant,
}

struct LoadMessage {
    generation: u64,
    path: PathBuf,
    result: Result<LoadedPhoto, String>,
}

struct ScanState {
    roots: Vec<PathBuf>,
    rx: Receiver<Result<loader::MediaLibrary, loader::ScanError>>,
    cancel: Arc<AtomicBool>,
    found: Arc<AtomicUsize>,
    started: Instant,
}

struct SmokeTest {
    started: Instant,
    ticks: u32,
    expect_media: bool,
    dealt: bool,
    closing: bool,
}

struct PhotoRoulette {
    all_library: Vec<PathBuf>,
    excluded_paths: HashSet<PathBuf>,
    library: Vec<PathBuf>,
    round: Option<Round>,
    round_started_at: Option<Instant>,
    current: Option<CurrentPhoto>,
    current_video: Option<CurrentVideo>,
    last_shown: Option<PathBuf>,
    pending: Option<PendingLoad>,
    pending_video: Option<PendingVideo>,
    generation: u64,
    tx: Sender<LoadMessage>,
    rx: Receiver<LoadMessage>,
    preload_tx: Sender<LoadMessage>,
    preload_rx: Receiver<LoadMessage>,
    preloading_path: Option<PathBuf>,
    preloaded_photo: Option<PreloadedPhoto>,
    settings: Settings,
    last_volume: f32,
    history: History,
    scan: Option<ScanState>,
    last_roots: Vec<PathBuf>,
    show_ffmpeg_dialog: bool,
    pending_ffmpeg_roots: Option<Vec<PathBuf>>,
    show_options_dialog: bool,
    show_shortcuts_dialog: bool,
    reset_round_armed: bool,
    last_skipped: Option<LastSkipped>,
    notice: Option<Notice>,
    restart_icon: egui::TextureHandle,
    auto_deal_deadline: Option<Instant>,
    last_pointer_activity: Instant,
    last_pointer_pos: Option<egui::Pos2>,
    geometry_dirty: bool,
    last_geometry_save: Instant,
    smoke_test: Option<SmokeTest>,
    ffmpeg_available: bool,
    existing_recent_folders: Vec<PathBuf>,
    copy_tx: Sender<Result<LoadedPhoto, String>>,
    copy_rx: Receiver<Result<LoadedPhoto, String>>,
    copying_photo: bool,
    deal_after_failure: bool,
    chrome_block_rects: Vec<egui::Rect>,
}

impl PhotoRoulette {
    fn new(
        cc: &eframe::CreationContext<'_>,
        initial_paths: Vec<PathBuf>,
        smoke_test: bool,
        settings: Settings,
    ) -> Self {
        theme::install(&cc.egui_ctx);
        cc.egui_ctx
            .send_viewport_cmd(egui::ViewportCommand::SetTheme(egui::SystemTheme::Dark));

        let restart_image = image::load_from_memory(include_bytes!("../assets/icons/restart.png"))
            .expect("the bundled restart icon should be valid")
            .to_rgba8();
        let restart_icon = cc.egui_ctx.load_texture(
            "restart-icon",
            egui::ColorImage::from_rgba_unmultiplied(
                [
                    restart_image.width() as usize,
                    restart_image.height() as usize,
                ],
                restart_image.as_raw(),
            ),
            egui::TextureOptions::LINEAR.with_mipmap_mode(Some(egui::TextureFilter::Linear)),
        );

        if let Some(ffmpeg) = settings.ffmpeg_path.as_ref().filter(|path| path.is_file()) {
            video::set_custom_ffmpeg(Some(ffmpeg.clone()));
        }
        let ffmpeg_available = video::is_available();
        let existing_recent_folders: Vec<PathBuf> = settings
            .recent_folders
            .iter()
            .filter(|path| path.is_dir())
            .take(5)
            .cloned()
            .collect();
        let last_volume = if settings.volume > 0.01 {
            settings.volume
        } else {
            0.85
        };
        let startup_roots = if smoke_test || !initial_paths.is_empty() {
            initial_paths
        } else {
            let mixed: Vec<PathBuf> = settings
                .last_folders
                .iter()
                .filter(|path| path.exists())
                .cloned()
                .collect();
            if !mixed.is_empty() {
                mixed
            } else {
                settings
                    .last_folder
                    .as_ref()
                    .filter(|path| path.exists())
                    .cloned()
                    .into_iter()
                    .collect()
            }
        };
        let expect_media = !startup_roots.is_empty();
        let smoke_test = smoke_test.then(|| SmokeTest {
            started: Instant::now(),
            ticks: 0,
            expect_media,
            dealt: false,
            closing: false,
        });

        let (tx, rx) = channel();
        let (preload_tx, preload_rx) = channel();
        let (copy_tx, copy_rx) = channel();
        let mut app = Self {
            all_library: Vec::new(),
            excluded_paths: HashSet::new(),
            library: Vec::new(),
            round: None,
            round_started_at: None,
            current: None,
            current_video: None,
            last_shown: None,
            pending: None,
            pending_video: None,
            generation: 0,
            tx,
            rx,
            preload_tx,
            preload_rx,
            preloading_path: None,
            preloaded_photo: None,
            settings,
            last_volume,
            history: History::default(),
            scan: None,
            last_roots: Vec::new(),
            show_ffmpeg_dialog: false,
            pending_ffmpeg_roots: None,
            show_options_dialog: false,
            show_shortcuts_dialog: false,
            reset_round_armed: false,
            last_skipped: None,
            notice: None,
            restart_icon,
            auto_deal_deadline: None,
            last_pointer_activity: Instant::now(),
            last_pointer_pos: None,
            geometry_dirty: false,
            last_geometry_save: Instant::now(),
            smoke_test,
            ffmpeg_available,
            existing_recent_folders,
            copy_tx,
            copy_rx,
            copying_photo: false,
            deal_after_failure: false,
            chrome_block_rects: Vec::new(),
        };

        if !startup_roots.is_empty() {
            app.start_scan(startup_roots, &cc.egui_ctx);
        }

        app
    }

    fn min_suspense(&self) -> Duration {
        if self.settings.dramatic_suspense && self.smoke_test.is_none() {
            MIN_SUSPENSE
        } else {
            Duration::ZERO
        }
    }

    fn active_folder(&self) -> Option<&Path> {
        if self.last_roots.len() == 1 && self.last_roots[0].is_dir() {
            Some(self.last_roots[0].as_path())
        } else {
            None
        }
    }

    fn current_path(&self) -> Option<&Path> {
        self.current_video
            .as_ref()
            .map(|video| video.path.as_path())
            .or_else(|| self.current.as_ref().map(|photo| photo.path.as_path()))
    }

    fn reset_auto_deal(&mut self) {
        self.auto_deal_deadline = self
            .settings
            .auto_deal_secs
            .map(|secs| Instant::now() + Duration::from_secs(secs));
    }

    fn flush_round_elapsed(&mut self) {
        if let (Some(round), Some(started)) = (self.round.as_mut(), self.round_started_at.take()) {
            round.elapsed_secs += started.elapsed().as_secs_f64();
            self.round_started_at = Some(Instant::now());
        }
    }

    fn persist_session(&mut self) {
        if self.smoke_test.is_some() || !self.settings.resume_round || self.last_roots.is_empty() {
            return;
        }
        let Some(folder) = self.last_roots.first().cloned() else {
            return;
        };
        let folders = self.last_roots.clone();
        self.flush_round_elapsed();
        let Some(mut round) = self.round.clone() else {
            return;
        };
        if let Some(pending) = self.pending.as_ref().filter(|p| p.intent.counts_as_dealt) {
            round.restore_pending(pending.path.clone());
        }
        if let Some(pending) = self
            .pending_video
            .as_ref()
            .filter(|p| p.intent.counts_as_dealt)
        {
            round.restore_pending(pending.path.clone());
        }
        if round.is_complete() {
            SavedRound::clear();
            return;
        }
        let saved = SavedRound {
            folder,
            folders,
            media_filter: self.settings.media_filter,
            last_shown: self.last_shown.clone(),
            round,
        };
        saved.save();
    }

    fn refresh_recent_folders(&mut self) {
        self.existing_recent_folders = self
            .settings
            .recent_folders
            .iter()
            .filter(|path| path.is_dir())
            .take(5)
            .cloned()
            .collect();
    }

    fn start_scan(&mut self, roots: Vec<PathBuf>, ctx: &egui::Context) {
        let mut roots: Vec<PathBuf> = roots
            .into_iter()
            .map(|root| std::fs::canonicalize(&root).unwrap_or(root))
            .collect();
        let mut seen_roots = Vec::new();
        roots.retain(|root| {
            if seen_roots.contains(root) {
                false
            } else {
                seen_roots.push(root.clone());
                true
            }
        });
        if roots.is_empty() {
            return;
        }

        if let Some(scan) = self.scan.take() {
            scan.cancel.store(true, Ordering::Relaxed);
        }
        self.pending_ffmpeg_roots = None;
        self.deal_after_failure = false;
        self.last_skipped = None;
        if let Some(video) = self.current_video.as_mut() {
            video.pause();
        }
        self.pending = None;
        self.pending_video = None;
        self.preloading_path = None;
        self.preloaded_photo = None;
        self.auto_deal_deadline = None;
        self.show_ffmpeg_dialog = false;

        let generation = self.generation.wrapping_add(1);
        self.generation = generation;
        let cancel = Arc::new(AtomicBool::new(false));
        let found = Arc::new(AtomicUsize::new(0));
        let (tx, rx) = channel();

        let thread_roots = roots.clone();
        let thread_cancel = Arc::clone(&cancel);
        let thread_found = Arc::clone(&found);
        let spawn = std::thread::Builder::new()
            .name("media-scan".to_owned())
            .spawn(move || {
                let result = loader::collect_media_interruptible(
                    &thread_roots,
                    &thread_cancel,
                    &thread_found,
                );
                let _ = tx.send(result);
            });

        match spawn {
            Ok(_) => {
                self.scan = Some(ScanState {
                    roots,
                    rx,
                    cancel,
                    found,
                    started: Instant::now(),
                });
                ctx.request_repaint();
            }
            Err(error) => {
                self.notify(
                    ctx,
                    NoticeKind::Error,
                    format!("Could not start the folder scan: {error}"),
                );
            }
        }
    }

    fn cancel_scan(&mut self, ctx: &egui::Context) {
        if let Some(scan) = self.scan.take() {
            scan.cancel.store(true, Ordering::Relaxed);
            ctx.request_repaint();
        }
    }

    fn poll_scan(&mut self, ctx: &egui::Context) {
        let Some(scan) = self.scan.as_ref() else {
            return;
        };

        let result = match scan.rx.try_recv() {
            Ok(result) => Some(result),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => Some(Err(loader::ScanError::Message(
                "The folder scan stopped unexpectedly.".to_owned(),
            ))),
        };
        let Some(result) = result else {
            ctx.request_repaint_after(Duration::from_millis(100));
            return;
        };

        let roots = self.scan.take().expect("scan state was just checked").roots;
        match result {
            Ok(library) => self.apply_library(roots, library, ctx),
            Err(loader::ScanError::Cancelled) => {}
            Err(loader::ScanError::Message(message)) => {
                self.notify(ctx, NoticeKind::Error, message);
            }
        }
        ctx.request_repaint();
    }

    fn filtered_media(&self, source: &[PathBuf]) -> Vec<PathBuf> {
        let ffmpeg_ok = self.ffmpeg_available;
        source
            .iter()
            .filter(|path| !self.excluded_paths.contains(*path))
            .filter(|path| {
                let is_video = loader::is_video_file(path);
                if is_video && !ffmpeg_ok {
                    return false;
                }
                match self.settings.media_filter {
                    MediaFilter::All => true,
                    MediaFilter::Photos => !is_video,
                    MediaFilter::Videos => is_video,
                }
            })
            .cloned()
            .collect()
    }

    fn apply_library(
        &mut self,
        roots: Vec<PathBuf>,
        library: loader::MediaLibrary,
        ctx: &egui::Context,
    ) {
        let mut all = library.media;
        let had_videos = all.iter().any(|path| loader::is_video_file(path));
        let skipped_videos = if self.ffmpeg_available {
            0
        } else {
            let before = all.len();
            all.retain(|path| !loader::is_video_file(path));
            before - all.len()
        };

        if all.is_empty() {
            self.notify(
                ctx,
                NoticeKind::Error,
                if skipped_videos > 0 {
                    "Only videos were found, and video playback needs ffmpeg.".to_owned()
                } else {
                    "No playable media found in that folder.".to_owned()
                },
            );
            if had_videos && skipped_videos > 0 {
                self.pending_ffmpeg_roots = Some(roots.clone());
                self.show_ffmpeg_dialog = true;
            }
            return;
        }

        self.pending_ffmpeg_roots = None;
        self.last_roots = roots;
        self.all_library = all;
        self.excluded_paths.clear();
        self.last_skipped = None;
        self.reset_round_armed = false;
        self.preloading_path = None;
        self.preloaded_photo = None;
        let filtered = self.filtered_media(&self.all_library);

        if filtered.is_empty() {
            // Fall back to ALL so the user isn't stuck with an empty deck after changing folders.
            self.settings.media_filter = MediaFilter::All;
            self.settings.save();
            self.library = self.filtered_media(&self.all_library);
        } else {
            self.library = filtered;
        }

        self.pending = None;
        self.pending_video = None;
        self.current = None;
        self.current_video = None;
        self.last_shown = None;
        self.round = None;
        self.round_started_at = None;
        self.history.clear();
        self.last_skipped = None;
        self.auto_deal_deadline = None;

        let mut resumed = false;
        let mut current_folders = self.last_roots.clone();
        current_folders.sort();
        if self.smoke_test.is_none()
            && self.settings.resume_round
            && !self.last_roots.is_empty()
            && let Some(saved) = SavedRound::load()
            && saved.resolved_folders() == current_folders
            && saved.media_filter == self.settings.media_filter
            && let Some(restored) = saved.round.sanitized_for_library(&self.library)
        {
            self.last_shown = saved.last_shown;
            self.round = Some(restored);
            self.round_started_at = Some(Instant::now());
            resumed = true;
        }
        if !resumed {
            self.start_round();
        }

        let images = self
            .library
            .iter()
            .filter(|path| loader::is_image_file(path))
            .count();
        let videos = self
            .library
            .iter()
            .filter(|path| loader::is_video_file(path))
            .count();
        let mut message = match (images, videos) {
            (1, 0) => "Loaded 1 photo.".to_owned(),
            (1, 1) => "Loaded 1 photo and 1 video.".to_owned(),
            (n, 0) => format!("Loaded {n} photos."),
            (0, 1) => "Loaded 1 video.".to_owned(),
            (0, n) => format!("Loaded {n} videos."),
            (n, 1) => format!("Loaded {n} photos and 1 video."),
            (n, m) => format!("Loaded {n} photos and {m} videos."),
        };
        if resumed && let Some(round) = &self.round {
            message.push_str(&format!(
                " Resumed round {} ({}/{}).",
                round.number, round.dealt, round.total
            ));
        }
        let skipped = library.skipped + skipped_videos;
        if skipped > 0 {
            message.push_str(&format!(
                " Skipped {} unreadable {}.",
                skipped,
                if skipped == 1 { "file" } else { "files" }
            ));
        }
        if skipped_videos > 0 {
            message.push_str(" Videos need ffmpeg.");
            self.show_ffmpeg_dialog = true;
        }
        if library.skipped_transcoded > 0 && !self.ffmpeg_available {
            message.push_str(" HEIC/AVIF needs ffmpeg on this platform.");
            self.show_ffmpeg_dialog = true;
        }
        self.notify(ctx, NoticeKind::Info, message);

        if self.smoke_test.is_none() && !self.last_roots.is_empty() {
            self.settings.last_folders = self.last_roots.clone();
            if let Some(folder) = self.active_folder().map(Path::to_path_buf) {
                self.settings.record_recent_folder(folder);
            } else if let Some(first) = self.last_roots.first().cloned() {
                self.settings.last_folder = Some(first);
            }
            self.settings.save();
            self.refresh_recent_folders();
        }

        ctx.request_repaint();
    }

    fn reapply_filter(&mut self, ctx: &egui::Context) {
        let filtered = self.filtered_media(&self.all_library);
        if !self.all_library.is_empty() && filtered.is_empty() {
            self.notify(
                ctx,
                NoticeKind::Error,
                format!(
                    "No {} found in this folder.",
                    self.settings.media_filter.label().to_ascii_lowercase()
                ),
            );
            self.settings.media_filter = MediaFilter::All;
            self.settings.save();
            return;
        }
        self.settings.save();
        if self.all_library.is_empty() {
            return;
        }

        self.library = filtered;
        self.pending = None;
        self.pending_video = None;
        self.current = None;
        self.current_video = None;
        self.last_shown = None;
        self.history.clear();
        self.auto_deal_deadline = None;
        self.round = None;
        self.last_skipped = None;
        self.clear_preload();
        self.start_round();
        SavedRound::clear();
        self.notify(
            ctx,
            NoticeKind::Info,
            format!(
                "Showing {} ({} items).",
                self.settings.media_filter.label().to_ascii_lowercase(),
                self.library.len()
            ),
        );
    }

    fn open_import(&mut self, ctx: &egui::Context) {
        let picked = rfd::FileDialog::new()
            .set_title("Choose a folder of photos and videos")
            .pick_folder();

        if let Some(folder) = picked {
            self.start_scan(vec![folder], ctx);
        }
    }

    fn open_add_folder(&mut self, ctx: &egui::Context) {
        let picked = rfd::FileDialog::new()
            .set_title("Add another folder to mix into the deck")
            .pick_folder();

        if let Some(folder) = picked {
            let folder = std::fs::canonicalize(&folder).unwrap_or(folder);
            let mut roots = self.last_roots.clone();
            if !roots.contains(&folder) {
                roots.push(folder);
            }
            self.start_scan(roots, ctx);
        }
    }

    fn remove_folder(&mut self, folder: &Path, ctx: &egui::Context) {
        let mut roots = self.last_roots.clone();
        roots.retain(|item| item != folder);
        if !roots.is_empty() {
            self.start_scan(roots, ctx);
        }
    }

    fn subfolder_badge(&self, path: &Path) -> Option<String> {
        if !self.settings.show_subfolder {
            return None;
        }
        let parent = path.parent()?;
        for root in &self.last_roots {
            if let Ok(rel) = parent.strip_prefix(root) {
                let text = rel
                    .components()
                    .map(|c| c.as_os_str().to_string_lossy())
                    .collect::<Vec<_>>()
                    .join(" / ");
                if !text.is_empty() {
                    return Some(text);
                }
            }
        }
        parent
            .file_name()
            .and_then(|name| name.to_str())
            .filter(|name| !name.is_empty())
            .map(str::to_owned)
    }

    fn clear_preload(&mut self) {
        self.preloading_path = None;
        self.preloaded_photo = None;
    }

    fn poll_preload(&mut self) {
        while let Ok(msg) = self.preload_rx.try_recv() {
            if msg.generation != self.generation {
                continue;
            }
            if self.preloading_path.as_deref() == Some(msg.path.as_path()) {
                self.preloading_path = None;
            }
            if let Ok(loaded) = msg.result {
                self.preloaded_photo = Some(PreloadedPhoto {
                    path: msg.path,
                    generation: msg.generation,
                    loaded,
                });
            }
        }
    }

    fn maybe_start_preload(&mut self) {
        if self.smoke_test.is_some()
            || self.scan.is_some()
            || self.pending.is_some()
            || self.pending_video.is_some()
            || self.preloading_path.is_some()
            || self.history.next().is_some()
        {
            return;
        }
        let Some(next) = self.round.as_ref().and_then(Round::peek_next) else {
            return;
        };
        if loader::is_video_file(next) {
            return;
        }
        if self
            .preloaded_photo
            .as_ref()
            .is_some_and(|item| item.generation == self.generation && item.path == next)
        {
            return;
        }

        let path = next.to_path_buf();
        let tx = self.preload_tx.clone();
        let generation = self.generation;
        let thread_path = path.clone();
        if std::thread::Builder::new()
            .name("photo-preload".to_owned())
            .spawn(move || {
                let result = std::panic::catch_unwind(|| loader::load_photo(&thread_path))
                    .unwrap_or_else(|_| Err("preload decoder panicked".to_owned()));
                let _ = tx.send(LoadMessage {
                    generation,
                    path: thread_path,
                    result,
                });
            })
            .is_ok()
        {
            self.preloading_path = Some(path);
        }
    }

    fn start_round(&mut self) {
        if self.library.is_empty() {
            self.round = None;
            self.round_started_at = None;
            return;
        }

        let number = self.round.as_ref().map_or(1, |round| round.number + 1);
        let mut rng = rand::rng();
        self.round = Some(Round::new(
            &self.library,
            number,
            self.last_shown.as_deref(),
            &mut rng,
        ));
        self.round_started_at = Some(Instant::now());
    }

    fn reset_round(&mut self, ctx: &egui::Context) {
        self.pending = None;
        self.pending_video = None;
        self.current = None;
        self.current_video = None;
        self.last_shown = None;
        self.history.clear();
        self.round = None;
        self.clear_preload();
        self.start_round();
        self.auto_deal_deadline = None;
        self.last_skipped = None;
        self.reset_round_armed = false;
        self.clear_preload();
        SavedRound::clear();
        self.notify(ctx, NoticeKind::Info, "Fresh round shuffled.".to_owned());
        ctx.request_repaint();
    }

    fn deal(&mut self, ctx: &egui::Context) {
        self.last_skipped = None;
        self.deal_next(ctx);
    }

    fn deal_next(&mut self, ctx: &egui::Context) {
        if self.scan.is_some() || self.pending.is_some() || self.pending_video.is_some() {
            return;
        }

        if self.library.is_empty() {
            self.open_import(ctx);
            return;
        }

        // If the user stepped back in history, Space/Deal steps forward through
        // those already-seen items before drawing a brand new card.
        if let Some((pos, path)) = self.history.next() {
            let intent = LoadIntent {
                counts_as_dealt: false,
                record_history: false,
                history_pos: Some(pos),
            };
            self.load_path(path, intent, 0.0, ctx);
            return;
        }

        if self.round.as_ref().is_none_or(|round| round.is_complete()) {
            self.start_round();
        }

        let next = self.round.as_mut().and_then(Round::next);
        let Some(path) = next else {
            self.notify(ctx, NoticeKind::Error, "The deck is empty.".to_owned());
            return;
        };

        let intent = LoadIntent {
            counts_as_dealt: true,
            record_history: true,
            history_pos: None,
        };
        self.load_path(path, intent, 0.0, ctx);
    }

    fn previous(&mut self, ctx: &egui::Context) {
        if self.scan.is_some() || self.pending.is_some() || self.pending_video.is_some() {
            return;
        }
        let Some((pos, path)) = self.history.previous() else {
            return;
        };
        self.last_skipped = None;
        let intent = LoadIntent {
            counts_as_dealt: false,
            record_history: false,
            history_pos: Some(pos),
        };
        self.load_path(path, intent, 0.0, ctx);
    }

    fn exclude_current(&mut self, ctx: &egui::Context) {
        if self.pending.is_some()
            || self
                .pending_video
                .as_ref()
                .is_some_and(|pending| pending.intent.counts_as_dealt)
        {
            return;
        }
        let Some(path) = self.current_path().map(Path::to_path_buf) else {
            return;
        };
        let name = display_name(&path);
        self.flush_round_elapsed();
        let was_stepped_back = self.history.next().is_some();
        self.last_skipped = Some(LastSkipped {
            path: path.clone(),
            name: name.clone(),
            prev_round: self.round.clone(),
            prev_history: self.history.clone(),
            prev_last_shown: self.last_shown.clone(),
            prev_library: self.library.clone(),
            expires_at: Instant::now() + UNDO_SKIP_TIMEOUT,
        });
        self.excluded_paths.insert(path.clone());
        self.library.retain(|item| item != &path);
        self.history.remove(&path);
        if self
            .preloaded_photo
            .as_ref()
            .is_some_and(|item| item.path == path)
        {
            self.clear_preload();
        }
        if let Some(round) = self.round.as_mut() {
            round.remove_pending(&path);
            round.mark_excluded_current();
        }
        self.current = None;
        self.current_video = None;
        self.auto_deal_deadline = None;

        if self.library.is_empty() {
            self.round = None;
            self.round_started_at = None;
            self.history.clear();
            SavedRound::clear();
            self.notify(
                ctx,
                NoticeKind::Info,
                format!("Skipped {name}. Deck is now empty."),
            );
        } else if was_stepped_back && let Some((pos, next)) = self.history.current() {
            self.persist_session();
            let intent = LoadIntent {
                counts_as_dealt: false,
                record_history: false,
                history_pos: Some(pos),
            };
            self.load_path(next, intent, 0.0, ctx);
        } else {
            self.persist_session();
            self.deal_next(ctx);
        }
        ctx.request_repaint();
    }

    fn undo_skip(&mut self, ctx: &egui::Context) {
        let Some(skipped) = self.last_skipped.take() else {
            return;
        };
        if Instant::now() >= skipped.expires_at {
            return;
        }
        self.excluded_paths.remove(&skipped.path);
        self.library = skipped.prev_library;
        self.round = skipped.prev_round;
        self.history = skipped.prev_history;
        self.last_shown = skipped.prev_last_shown;
        self.pending = None;
        self.pending_video = None;
        self.auto_deal_deadline = None;
        self.clear_preload();
        self.round_started_at = self.round.as_ref().map(|_| Instant::now());
        self.persist_session();

        let intent = LoadIntent {
            counts_as_dealt: false,
            record_history: false,
            history_pos: None,
        };
        self.load_path(skipped.path, intent, 0.0, ctx);
        self.notify(ctx, NoticeKind::Info, format!("Restored {}.", skipped.name));
        ctx.request_repaint();
    }

    fn reveal_current(&mut self, ctx: &egui::Context) {
        let Some(path) = self.current_path().map(Path::to_path_buf) else {
            return;
        };
        if let Err(error) = platform::reveal_in_file_manager(&path) {
            self.notify(ctx, NoticeKind::Error, error);
        }
    }

    fn copy_current_photo(&mut self, ctx: &egui::Context) {
        let Some(photo) = self.current.as_ref() else {
            if self.current_video.is_some() {
                self.notify(
                    ctx,
                    NoticeKind::Info,
                    "Copying only works for photos right now.".to_owned(),
                );
            }
            return;
        };

        if let Some(color_image) = photo.current_frame_image() {
            ctx.copy_image(color_image);
            self.notify(
                ctx,
                NoticeKind::Info,
                "Copied photo to clipboard.".to_owned(),
            );
            return;
        }
        if self.copying_photo {
            self.notify(
                ctx,
                NoticeKind::Info,
                "Still copying the last photo…".to_owned(),
            );
            return;
        }

        let path = photo.path.clone();
        let tx = self.copy_tx.clone();
        let wake_ctx = ctx.clone();
        let spawn = std::thread::Builder::new()
            .name("photo-copy".to_owned())
            .spawn(move || {
                let result = std::panic::catch_unwind(|| loader::load_photo(&path))
                    .unwrap_or_else(|_| Err("the image decoder panicked".to_owned()));
                let _ = tx.send(result);
                wake_ctx.request_repaint();
            });
        match spawn {
            Ok(_) => self.copying_photo = true,
            Err(error) => {
                self.notify(
                    ctx,
                    NoticeKind::Error,
                    format!("Couldn't start the photo copy: {error}"),
                );
            }
        }
    }

    fn poll_copy(&mut self, ctx: &egui::Context) {
        while let Ok(result) = self.copy_rx.try_recv() {
            self.copying_photo = false;
            match result {
                Ok(loaded) => {
                    ctx.copy_image(loaded.image.as_ref().clone());
                    self.notify(
                        ctx,
                        NoticeKind::Info,
                        "Copied photo to clipboard.".to_owned(),
                    );
                }
                Err(error) => {
                    self.notify(
                        ctx,
                        NoticeKind::Error,
                        format!("Couldn't copy photo: {error}"),
                    );
                }
            }
            ctx.request_repaint();
        }
    }

    fn restore_previous_media(&mut self, was_playing: bool) {
        if was_playing
            && let Some(video) = self.current_video.as_mut()
            && video.is_paused()
        {
            video.toggle_pause();
        }
    }

    fn load_path(
        &mut self,
        path: PathBuf,
        intent: LoadIntent,
        start_offset: f64,
        ctx: &egui::Context,
    ) {
        self.auto_deal_deadline = None;
        let previous_playing = self
            .current_video
            .as_ref()
            .is_some_and(|video| !video.is_paused() && !video.ended);
        if previous_playing && let Some(video) = self.current_video.as_mut() {
            video.pause();
        }

        if loader::is_video_file(&path) {
            match PendingVideo::start(path.clone(), intent, start_offset, None, None) {
                Ok(mut pending) => {
                    pending.previous_playing = previous_playing;
                    self.pending_video = Some(pending);
                }
                Err(error) => {
                    self.restore_previous_media(previous_playing);
                    if intent.counts_as_dealt {
                        self.handle_media_failure(path, error, ctx);
                    } else {
                        self.notify(
                            ctx,
                            NoticeKind::Error,
                            format!("Couldn't reopen {}.", display_name(&path)),
                        );
                    }
                    return;
                }
            }
        } else {
            let preloaded_result = if let Some(item) = self.preloaded_photo.take()
                && item.generation == self.generation
                && item.path == path
            {
                Some(Ok(item.loaded))
            } else {
                None
            };
            let needs_spawn = preloaded_result.is_none();

            self.pending = Some(PendingLoad {
                path: path.clone(),
                generation: self.generation,
                started: Instant::now(),
                result: preloaded_result,
                intent,
                previous_playing,
            });

            if needs_spawn {
                let tx = self.tx.clone();
                let generation = self.generation;
                let thread_path = path.clone();
                let spawn_result = std::thread::Builder::new()
                    .name("photo-decode".to_owned())
                    .spawn(move || {
                        let result = std::panic::catch_unwind(|| loader::load_photo(&thread_path))
                            .unwrap_or_else(|_| Err("the image decoder panicked".to_owned()));
                        let _ = tx.send(LoadMessage {
                            generation,
                            path: thread_path,
                            result,
                        });
                    });

                if let Err(error) = spawn_result {
                    self.pending = None;
                    self.restore_previous_media(previous_playing);
                    if intent.counts_as_dealt {
                        self.handle_media_failure(
                            path,
                            format!("could not start image decoder: {error}"),
                            ctx,
                        );
                    } else {
                        self.notify(
                            ctx,
                            NoticeKind::Error,
                            format!("Couldn't reopen {}.", display_name(&path)),
                        );
                    }
                    return;
                }
            }
        }

        ctx.request_repaint();
    }

    fn handle_media_failure(&mut self, path: PathBuf, error: String, ctx: &egui::Context) {
        eprintln!("Photo Roulette: could not open {}: {error}", path.display());

        self.last_skipped = None;
        self.all_library.retain(|media| media != &path);
        self.library.retain(|media| media != &path);
        self.history.remove(&path);
        if let Some(round) = self.round.as_mut() {
            round.mark_unreadable();
        }

        if self.library.is_empty() {
            self.round = None;
            self.round_started_at = None;
            self.history.clear();
            SavedRound::clear();
            self.deal_after_failure = false;
            self.notify(
                ctx,
                NoticeKind::Error,
                "That was the last readable file. Import a folder to try again.".to_owned(),
            );
            ctx.send_viewport_cmd(egui::ViewportCommand::Title("Photo Roulette".to_owned()));
        } else {
            self.persist_session();
            self.notify(
                ctx,
                NoticeKind::Error,
                format!("Couldn't open {}. Skipped it.", display_name(&path)),
            );
            if self.current.is_none() && self.current_video.is_none() {
                self.deal_after_failure = true;
            }
        }

        ctx.request_repaint();
    }

    fn poll_image_load(&mut self, ctx: &egui::Context) {
        while let Ok(message) = self.rx.try_recv() {
            if let Some(pending) = self.pending.as_mut()
                && pending.generation == message.generation
                && pending.path == message.path
            {
                pending.result = Some(message.result);
            }
        }

        let Some(pending) = self.pending.as_ref() else {
            return;
        };

        let suspense = self.min_suspense();
        if pending.result.is_none() || pending.started.elapsed() < suspense {
            ctx.request_repaint_after(Duration::from_millis(33));
            return;
        }

        let pending = self.pending.take().expect("pending load was just checked");
        let result = pending.result.expect("load result was just checked");
        let intent = pending.intent;
        let previous_playing = pending.previous_playing;

        match result {
            Ok(loaded) => {
                let texture = ctx.load_texture(
                    format!("photo:{}", pending.path.display()),
                    Arc::clone(&loaded.image),
                    egui::TextureOptions::LINEAR
                        .with_mipmap_mode(Some(egui::TextureFilter::Linear)),
                );
                let animation = loaded.animation.map(AnimationState::new);

                self.current = Some(CurrentPhoto {
                    texture,
                    path: pending.path.clone(),
                    revealed_at: Instant::now(),
                    animation,
                    ambient_color: loaded.ambient_color,
                });
                self.current_video = None;
                self.apply_load_intent(&pending.path, false, intent);
                self.last_shown = Some(pending.path);
                self.reset_auto_deal();
                self.persist_session();

                ctx.request_repaint();
            }
            Err(error) => {
                self.restore_previous_media(previous_playing);
                if intent.counts_as_dealt {
                    self.handle_media_failure(pending.path, error, ctx);
                } else {
                    eprintln!(
                        "Photo Roulette: could not reopen {}: {error}",
                        pending.path.display()
                    );
                    self.notify(
                        ctx,
                        NoticeKind::Error,
                        format!("Couldn't reopen {}.", display_name(&pending.path)),
                    );
                }
            }
        }
    }

    fn apply_load_intent(&mut self, path: &Path, is_video: bool, intent: LoadIntent) {
        if intent.record_history {
            self.history.record(path.to_path_buf());
        } else if let Some(pos) = intent.history_pos {
            self.history.set_pos(pos);
        }
        if intent.counts_as_dealt
            && let Some(round) = self.round.as_mut()
        {
            round.mark_dealt(is_video);
        }
    }

    fn poll_video_load(&mut self, ctx: &egui::Context) {
        let suspense = self.min_suspense();
        let Some(pending) = self.pending_video.as_mut() else {
            return;
        };

        if (pending.info.is_none() || pending.first_frame.is_none())
            && let Some(rx) = pending.rx.as_ref()
        {
            loop {
                match rx.try_recv() {
                    Ok(video::VideoMessage::Ready(info)) => pending.info = Some(info),
                    Ok(video::VideoMessage::Frame(image)) => {
                        pending.first_frame = Some(image);
                        break;
                    }
                    Ok(video::VideoMessage::End) => {
                        pending.ended = true;
                        break;
                    }
                    Ok(video::VideoMessage::Error(error)) => {
                        pending.error = Some(error);
                        break;
                    }
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => {
                        pending
                            .error
                            .get_or_insert_with(|| "video decoder disconnected".to_owned());
                        break;
                    }
                }
            }
        }

        let ready = pending.info.is_some() && pending.first_frame.is_some();
        let suspense_done =
            !pending.intent.counts_as_dealt || pending.started.elapsed() >= suspense;
        if pending.error.is_none() && (!ready || !suspense_done) {
            ctx.request_repaint_after(Duration::from_millis(33));
            return;
        }

        let mut pending = self
            .pending_video
            .take()
            .expect("pending video was just checked");
        let intent = pending.intent;
        let previous_playing = pending.previous_playing;
        if let Some(error) = pending.error.take() {
            self.restore_previous_media(previous_playing);
            if intent.counts_as_dealt {
                self.handle_media_failure(pending.path.clone(), error, ctx);
            } else {
                if let Some(video) = self.current_video.as_mut() {
                    video.cancel_scrub();
                }
                eprintln!("Photo Roulette: video load failed: {error}");
                self.notify(
                    ctx,
                    NoticeKind::Error,
                    "Couldn't open this video.".to_owned(),
                );
            }
            return;
        }

        let (Some(info), Some(first_frame), Some(rx)) = (
            pending.info.take(),
            pending.first_frame.take(),
            pending.rx.take(),
        ) else {
            self.restore_previous_media(previous_playing);
            if intent.counts_as_dealt {
                self.handle_media_failure(
                    pending.path.clone(),
                    "the video decoder returned no frames".to_owned(),
                    ctx,
                );
            } else {
                if let Some(video) = self.current_video.as_mut() {
                    video.cancel_scrub();
                }
                self.notify(
                    ctx,
                    NoticeKind::Error,
                    "Couldn't open this video.".to_owned(),
                );
            }
            return;
        };

        let same_video = self
            .current_video
            .as_ref()
            .is_some_and(|video| video.path == pending.path);
        let texture = ctx.load_texture(
            format!("video:{}", pending.path.display()),
            first_frame,
            egui::TextureOptions::LINEAR,
        );
        let now = Instant::now();
        let audio_cache = info.audio;
        let audio = audio_cache.as_ref().and_then(|audio| {
            video::play_audio(&audio.path, pending.start_offset, self.settings.volume)
        });
        let cancel = Arc::clone(&pending.cancel);
        // Prevent PendingVideo::drop from cancelling the stream we just promoted.
        pending.cancel = Arc::new(AtomicBool::new(false));

        self.current = None;
        self.current_video = Some(CurrentVideo {
            texture,
            path: pending.path.clone(),
            duration: info.duration,
            rx,
            cancel,
            started_at: now,
            revealed_at: if same_video { None } else { Some(now) },
            next_frame_due: now + Duration::from_secs_f64(1.0 / 30.0),
            drop_frames: 0,
            base_offset: pending.start_offset,
            ended: pending.ended,
            paused_at: None,
            scrubbing: false,
            scrub_target: None,
            error: None,
            audio,
            audio_cache,
        });
        self.apply_load_intent(&pending.path, true, intent);
        self.last_shown = Some(pending.path.clone());
        self.reset_auto_deal();
        self.persist_session();

        ctx.request_repaint();
    }

    fn replay_video(&mut self, ctx: &egui::Context) {
        if self.pending.is_some() || self.pending_video.is_some() {
            return;
        }
        let Some((path, audio_cache, duration)) = self.current_video.as_ref().map(|video| {
            (
                video.path.clone(),
                video.audio_cache.clone(),
                video.duration,
            )
        }) else {
            return;
        };

        match PendingVideo::start(path, LoadIntent::default(), 0.0, audio_cache, duration) {
            Ok(mut pending) => {
                pending.previous_playing = self
                    .current_video
                    .as_ref()
                    .is_some_and(|video| !video.is_paused() && !video.ended);
                if let Some(video) = self.current_video.as_mut() {
                    video.cancel_scrub();
                    video.pause();
                }
                self.pending_video = Some(pending);
                ctx.request_repaint();
            }
            Err(error) => {
                eprintln!("Photo Roulette: could not replay video: {error}");
                self.notify(
                    ctx,
                    NoticeKind::Error,
                    "Couldn't replay this video.".to_owned(),
                );
            }
        }
    }

    fn seek_video(&mut self, ctx: &egui::Context, target: f64) {
        if self.pending.is_some() {
            return;
        }
        let Some((path, audio_cache, duration)) = self.current_video.as_ref().map(|video| {
            (
                video.path.clone(),
                video.audio_cache.clone(),
                video.duration,
            )
        }) else {
            return;
        };
        let target = match duration {
            Some(duration) => target.clamp(0.0, (duration - 0.15).max(0.0)),
            None => target.max(0.0),
        };

        // Always clear scrub state so a failed seek can never lock up controls.
        if let Some(video) = self.current_video.as_mut() {
            video.cancel_scrub();
        }

        // Cancel any previous in-flight seek so rapid arrow presses stay snappy.
        self.pending_video = None;

        match PendingVideo::start(path, LoadIntent::default(), target, audio_cache, duration) {
            Ok(mut pending) => {
                pending.previous_playing = self
                    .current_video
                    .as_ref()
                    .is_some_and(|video| !video.is_paused() && !video.ended);
                if let Some(video) = self.current_video.as_mut() {
                    video.pause();
                }
                self.pending_video = Some(pending);
                ctx.request_repaint();
            }
            Err(error) => {
                eprintln!("Photo Roulette: could not seek video: {error}");
                self.notify(
                    ctx,
                    NoticeKind::Error,
                    "Couldn't seek this video.".to_owned(),
                );
            }
        }
    }

    fn update_current_media(&mut self, ctx: &egui::Context) {
        if let Some(photo) = self.current.as_mut() {
            photo.update(ctx);
        }

        let mut error = None;
        let mut should_loop = false;
        if let Some(video) = self.current_video.as_mut() {
            let was_ended = video.ended;
            video.update(ctx);
            error = video.error.take();
            if error.is_some() {
                video.stop_audio();
            } else if !was_ended && video.ended && self.settings.loop_videos {
                should_loop = true;
            }
        }

        if let Some(error) = error {
            eprintln!("Photo Roulette: video playback error: {error}");
            self.notify(
                ctx,
                NoticeKind::Error,
                "This video couldn't play all the way through.".to_owned(),
            );
        } else if should_loop {
            self.replay_video(ctx);
        }
    }

    fn update_auto_deal(&mut self, ctx: &egui::Context) {
        let Some(secs) = self.settings.auto_deal_secs else {
            self.auto_deal_deadline = None;
            return;
        };
        if self.show_ffmpeg_dialog || self.show_options_dialog || self.show_shortcuts_dialog {
            // Freeze the countdown while a dialog/drawer is open instead of
            // letting it expire and dealing immediately when it closes.
            if let Some(deadline) = self.auto_deal_deadline.as_mut() {
                let dt = ctx.input(|input| input.stable_dt).clamp(0.0, 0.25);
                *deadline += Duration::from_secs_f32(dt);
            }
            return;
        }
        if self.smoke_test.is_some()
            || self.scan.is_some()
            || self.pending.is_some()
            || self.pending_video.is_some()
            || self.library.is_empty()
            || self.current_path().is_none()
        {
            return;
        }
        // Let videos finish playing before auto-dealing, unless paused.
        if let Some(video) = &self.current_video
            && (!video.ended || video.scrubbing || self.settings.loop_videos)
        {
            self.auto_deal_deadline = Some(Instant::now() + Duration::from_secs(secs));
            return;
        }
        let Some(deadline) = self.auto_deal_deadline else {
            self.auto_deal_deadline = Some(Instant::now() + Duration::from_secs(secs));
            return;
        };
        if Instant::now() >= deadline {
            self.deal(ctx);
        } else {
            ctx.request_repaint_after(Duration::from_millis(250));
        }
    }

    fn track_window_geometry(&mut self, ctx: &egui::Context) {
        if self.smoke_test.is_some() {
            return;
        }
        let (fullscreen, maximized, inner_rect, outer_rect) = ctx.input(|input| {
            let vp = input.viewport();
            (
                vp.fullscreen.unwrap_or(false),
                vp.maximized.unwrap_or(false),
                vp.inner_rect,
                vp.outer_rect,
            )
        });
        if fullscreen {
            return;
        }

        if self.settings.window_maximized != maximized {
            self.settings.window_maximized = maximized;
            self.geometry_dirty = true;
        }
        if !maximized {
            if let Some(rect) = inner_rect {
                let size = [rect.width().round(), rect.height().round()];
                if self.settings.window_size != Some(size) && size[0] >= 400.0 && size[1] >= 300.0 {
                    self.settings.window_size = Some(size);
                    self.geometry_dirty = true;
                }
            }
            if let Some(rect) = outer_rect {
                let pos = [rect.min.x.round(), rect.min.y.round()];
                if self.settings.window_pos != Some(pos) {
                    self.settings.window_pos = Some(pos);
                    self.geometry_dirty = true;
                }
            }
        }
        if self.geometry_dirty && self.last_geometry_save.elapsed() > Duration::from_secs(2) {
            self.settings.save();
            self.geometry_dirty = false;
            self.last_geometry_save = Instant::now();
        }
    }

    fn notify(&mut self, ctx: &egui::Context, kind: NoticeKind, text: String) {
        let now = ctx.input(|input| input.time);
        let lifetime = match kind {
            NoticeKind::Info => 4.0,
            NoticeKind::Error => 6.0,
        };
        self.notice = Some(Notice {
            text,
            kind,
            until: now + lifetime,
        });
    }

    fn handle_input(&mut self, ctx: &egui::Context) {
        let dropped: Vec<PathBuf> = ctx.input(|input| {
            input
                .raw
                .dropped_files
                .iter()
                .map(|file| file.path().to_path_buf())
                .collect()
        });
        if !dropped.is_empty() {
            self.start_scan(dropped, ctx);
        }

        let escape = ctx.input(|input| input.key_pressed(egui::Key::Escape));
        if escape
            && (self.show_options_dialog || self.show_ffmpeg_dialog || self.show_shortcuts_dialog)
        {
            self.show_options_dialog = false;
            self.reset_round_armed = false;
            self.show_ffmpeg_dialog = false;
            self.pending_ffmpeg_roots = None;
            self.show_shortcuts_dialog = false;
            return;
        }
        if escape && ctx.input(|input| input.viewport().fullscreen.unwrap_or(false)) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(false));
            return;
        }

        let question_key = ctx.input(|input| {
            input
                .events
                .iter()
                .any(|ev| matches!(ev, egui::Event::Text(t) if t == "?"))
        });
        if question_key && !self.show_ffmpeg_dialog && !self.show_options_dialog {
            self.show_shortcuts_dialog = !self.show_shortcuts_dialog;
            return;
        }

        // Ignore stage shortcuts while a modal dialog is open.
        if self.show_ffmpeg_dialog || self.show_options_dialog || self.show_shortcuts_dialog {
            return;
        }

        let focused = ctx.memory(|memory| memory.focused().is_some());
        let (
            space,
            replay_key,
            pause_key,
            previous_key,
            mute_key,
            seek_left,
            seek_right,
            fullscreen_key,
            reveal_key,
            copy_key,
            exclude_key,
            undo_key,
            open_key,
            fullscreen_now,
        ) = ctx.input(|input| {
            (
                input.key_pressed(egui::Key::Space) && input.modifiers.is_none(),
                input.key_pressed(egui::Key::R) && input.modifiers.is_none(),
                input.key_pressed(egui::Key::P) && input.modifiers.is_none(),
                input.key_pressed(egui::Key::Backspace) && input.modifiers.is_none(),
                input.key_pressed(egui::Key::M) && input.modifiers.is_none(),
                input.key_pressed(egui::Key::ArrowLeft) && input.modifiers.is_none(),
                input.key_pressed(egui::Key::ArrowRight) && input.modifiers.is_none(),
                input.key_pressed(egui::Key::F) && input.modifiers.is_none(),
                input.key_pressed(egui::Key::E) && input.modifiers.is_none(),
                input.key_pressed(egui::Key::C) && input.modifiers.is_none(),
                input.key_pressed(egui::Key::X) && input.modifiers.is_none(),
                input.key_pressed(egui::Key::Z) && input.modifiers.is_none(),
                input.modifiers.command && input.key_pressed(egui::Key::O),
                input.viewport().fullscreen.unwrap_or(false),
            )
        });

        if fullscreen_key {
            ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(!fullscreen_now));
        }

        if open_key {
            self.open_import(ctx);
        }

        if replay_key {
            self.replay_video(ctx);
        }

        if pause_key {
            if self.current_video.as_ref().is_some_and(|v| v.ended) {
                self.replay_video(ctx);
            } else if let Some(video) = self.current_video.as_mut() {
                video.toggle_pause();
                ctx.request_repaint();
            } else if let Some(photo) = self.current.as_mut()
                && photo.toggle_animation_pause()
            {
                ctx.request_repaint();
            }
        }

        if mute_key {
            self.toggle_mute();
        }

        if reveal_key {
            self.reveal_current(ctx);
        }

        if copy_key {
            self.copy_current_photo(ctx);
        }

        if exclude_key {
            self.exclude_current(ctx);
        }

        if undo_key && !focused && self.last_skipped.is_some() {
            self.undo_skip(ctx);
        }

        if previous_key && !focused {
            self.previous(ctx);
        }

        if (seek_left || seek_right) && !focused {
            if self.pending.is_none()
                && let Some(video) = &self.current_video
                && !video.scrubbing
            {
                let delta = if seek_left { -5.0 } else { 5.0 };
                let base = self
                    .pending_video
                    .as_ref()
                    .map_or_else(|| video.elapsed(), |pending| pending.start_offset);
                self.seek_video(ctx, base + delta);
            } else if self.current_video.is_none() && self.scan.is_none() {
                if seek_left {
                    self.previous(ctx);
                } else if !self.library.is_empty() {
                    self.deal(ctx);
                }
            }
        }

        if space && !focused && !self.library.is_empty() && self.scan.is_none() {
            self.deal(ctx);
        }
    }

    fn toggle_mute(&mut self) {
        if self.settings.volume > 0.001 {
            self.last_volume = self.settings.volume;
            self.settings.volume = 0.0;
        } else {
            self.settings.volume = self.last_volume.clamp(0.05, 1.0);
        }
        self.apply_volume();
        self.settings.save();
    }

    fn apply_volume(&mut self) {
        self.settings.volume = self.settings.volume.clamp(0.0, 1.0);
        if self.settings.volume > 0.001 {
            self.last_volume = self.settings.volume;
        }
        if let Some(video) = &self.current_video {
            video.set_volume(self.settings.volume);
        }
    }

    fn smoke_test_tick(&mut self, ctx: &egui::Context) {
        let Some(smoke) = self.smoke_test.as_ref() else {
            return;
        };
        if smoke.closing {
            return;
        }

        let ticks = smoke.ticks + 1;
        let started = smoke.started;
        let expect_media = smoke.expect_media;
        let dealt = smoke.dealt;
        if let Some(smoke) = self.smoke_test.as_mut() {
            smoke.ticks = ticks;
        }

        if started.elapsed() > Duration::from_secs(30) {
            eprintln!("GUI smoke test timed out");
            std::process::exit(1);
        }
        if ticks < 3 || self.scan.is_some() {
            ctx.request_repaint();
            return;
        }
        if self.pending.is_some() || self.pending_video.is_some() {
            ctx.request_repaint();
            return;
        }
        if self.library.is_empty() {
            if expect_media {
                eprintln!("GUI smoke test failed: no media loaded");
                std::process::exit(1);
            }
            println!("GUI smoke test ok (empty state)");
            if let Some(smoke) = self.smoke_test.as_mut() {
                smoke.closing = true;
            }
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            return;
        }
        if !dealt {
            if let Some(smoke) = self.smoke_test.as_mut() {
                smoke.dealt = true;
            }
            self.deal(ctx);
            ctx.request_repaint();
            return;
        }
        if self.current.is_some() || self.current_video.is_some() {
            println!("GUI smoke test ok (media rendered)");
            if let Some(smoke) = self.smoke_test.as_mut() {
                smoke.closing = true;
            }
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            return;
        }
        ctx.request_repaint();
    }

    fn top_bar(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        egui::Panel::top("top-bar")
            .resizable(false)
            .show_separator_line(false)
            .frame(egui::Frame::NONE.fill(BG).inner_margin(Margin {
                left: 24,
                right: 24,
                top: 14,
                bottom: 8,
            }))
            .show(ui, |ui| self.top_bar_contents(ui, ctx));
    }

    fn top_bar_contents(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        ui.horizontal(|ui| {
            let left_max = (ui.available_width() - 320.0).max(200.0);
            ui.allocate_ui_with_layout(
                vec2(left_max, 34.0),
                Layout::left_to_right(Align::BOTTOM),
                |ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    ui.label(
                        RichText::new("PHOTO ")
                            .font(theme::display_font(theme::TYPE_DISPLAY_SM))
                            .color(TEXT)
                            .extra_letter_spacing(-0.3),
                    );
                    ui.label(
                        RichText::new("ROULETTE")
                            .font(theme::display_font(theme::TYPE_DISPLAY_SM))
                            .color(ACCENT)
                            .extra_letter_spacing(-0.3),
                    );
                    if ui.available_width() > 150.0 {
                        ui.add_space(10.0);
                        ui.label(
                            RichText::new("Deal the evidence.")
                                .font(theme::body_font(theme::TYPE_BODY))
                                .color(MUTED),
                        );
                    }
                },
            );

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                let label = if self.library.is_empty() {
                    "Import folder"
                } else {
                    "Change folder"
                };
                let response = secondary_button(ui, label, vec2(124.0, 34.0));
                if response.clicked() {
                    response.surrender_focus();
                    self.open_import(ctx);
                }

                if !self.library.is_empty() {
                    let add_btn = secondary_button(ui, "+ Add", vec2(68.0, 34.0))
                        .on_hover_text("Add another folder to mix into this deck");
                    if add_btn.clicked() {
                        add_btn.surrender_focus();
                        self.open_add_folder(ctx);
                    }
                }

                let opts = options_pill_button(ui, self.show_options_dialog);
                if opts.clicked() {
                    opts.surrender_focus();
                    self.show_options_dialog = !self.show_options_dialog;
                    if self.show_options_dialog {
                        self.refresh_recent_folders();
                    } else {
                        self.reset_round_armed = false;
                    }
                }
            });
        });
    }

    fn bottom_bar(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        egui::Panel::bottom("bottom-bar")
            .resizable(false)
            .show_separator_line(false)
            .frame(egui::Frame::NONE.fill(BG).inner_margin(Margin {
                left: 24,
                right: 24,
                top: 8,
                bottom: 14,
            }))
            .show(ui, |ui| self.bottom_bar_contents(ui, ctx));
    }

    fn bottom_bar_contents(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        self.draw_status_row(ui, ctx);
        ui.add_space(10.0);

        ui.vertical_centered(|ui| {
            let enabled =
                self.scan.is_none() && self.pending.is_none() && self.pending_video.is_none();
            let can_go_back = self.history.can_go_back();
            let label = self.primary_label();
            let key_hint = (enabled && !self.library.is_empty()).then_some("Space");
            let back_w = 104.0;
            let gap = ui.spacing().item_spacing.x;
            let primary_w = (ui.available_width() - back_w - gap).clamp(240.0, 390.0);

            ui.horizontal(|ui| {
                let row_width = back_w + gap + primary_w;
                ui.add_space(((ui.available_width() - row_width) * 0.5).max(0.0));
                let back = ui.add_enabled_ui(can_go_back, |ui| {
                    secondary_button(ui, "‹ Back", vec2(back_w, 52.0))
                });
                if back.inner.clicked() {
                    back.inner.surrender_focus();
                    self.previous(ctx);
                }
                let response =
                    primary_button_with_hint(ui, label, key_hint, vec2(primary_w, 52.0), enabled);
                if response.clicked() {
                    response.surrender_focus();
                    self.deal(ctx);
                }
            });

            ui.add_space(6.0);
            ui.label(
                RichText::new(self.hint_text())
                    .font(theme::body_font(theme::TYPE_UI))
                    .color(MUTED),
            );
        });
    }

    /// Fullscreen chrome rendered as floating overlays so it can fade smoothly
    /// instead of snapping the stage layout.
    fn floating_chrome(&mut self, ctx: &egui::Context, alpha: f32) {
        let screen = ctx.content_rect();
        let mut rects = Vec::new();
        let top_response = egui::Area::new(egui::Id::unique("fullscreen-top-chrome"))
            .order(egui::Order::Foreground)
            .fixed_pos(screen.min)
            .interactable(true)
            .show(ctx, |ui| {
                ui.multiply_opacity(alpha);
                ui.set_width(screen.width());
                egui::Frame::NONE
                    .fill(BG)
                    .inner_margin(Margin {
                        left: 24,
                        right: 24,
                        top: 14,
                        bottom: 8,
                    })
                    .show(ui, |ui| self.top_bar_contents(ui, ctx));
            });
        rects.push(top_response.response.rect);
        let bottom_response = egui::Area::new(egui::Id::unique("fullscreen-bottom-chrome"))
            .order(egui::Order::Foreground)
            .anchor(Align2::LEFT_BOTTOM, vec2(0.0, 0.0))
            .interactable(true)
            .show(ctx, |ui| {
                ui.multiply_opacity(alpha);
                ui.set_width(screen.width());
                egui::Frame::NONE
                    .fill(BG)
                    .inner_margin(Margin {
                        left: 24,
                        right: 24,
                        top: 8,
                        bottom: 14,
                    })
                    .show(ui, |ui| self.bottom_bar_contents(ui, ctx));
            });
        rects.push(bottom_response.response.rect);
        self.chrome_block_rects = rects;
    }

    fn draw_status_row(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let wide = ui.available_width() >= 900.0;
        ui.horizontal(|ui| {
            match &self.round {
                Some(round) => {
                    let complete = round.is_complete()
                        && self.pending.is_none()
                        && (self.pending_video.is_none() || self.current_video.is_some());
                    let label = if complete {
                        format!("ROUND {} DONE", round.number)
                    } else {
                        format!("ROUND {}", round.number)
                    };
                    ui.label(
                        RichText::new(label)
                            .font(theme::bold_font(theme::TYPE_BADGE))
                            .color(if complete { GOOD } else { ACCENT })
                            .extra_letter_spacing(0.6),
                    );
                    ui.add_space(4.0);
                    // Fixed slot for the widest `dealt / total` pair so the
                    // progress bar and trailing badges stay put as counts grow.
                    let counter_font = theme::bold_font(theme::TYPE_UI);
                    let digits = round.total.to_string().len().max(1);
                    let digit_slot =
                        widgets::widest_digit_repeat(ui, counter_font.clone(), TEXT, digits);
                    let widest = format!("{digit_slot} / {digit_slot}");
                    widgets::fixed_width_label(
                        ui,
                        &format!("{} / {}", round.dealt, round.total),
                        &widest,
                        counter_font,
                        TEXT,
                    );
                    if round.total > 0 {
                        let bar_w = if wide { 96.0 } else { 58.0 };
                        let (bar_rect, _) =
                            ui.allocate_exact_size(vec2(bar_w, 6.0), Sense::hover());
                        let pct = (round.dealt as f32 / round.total as f32).clamp(0.0, 1.0);
                        ui.painter()
                            .rect_filled(bar_rect, CornerRadius::same(99), BORDER);
                        if pct > 0.0 {
                            let fill = egui::Rect::from_min_size(
                                bar_rect.min,
                                vec2(bar_rect.width() * pct, bar_rect.height()),
                            );
                            ui.painter().rect_filled(
                                fill,
                                CornerRadius::same(99),
                                if complete { GOOD } else { ACCENT },
                            );
                        }
                    }

                    let mut extras: Vec<String> = Vec::new();
                    if self.settings.media_filter != MediaFilter::All {
                        extras.push(self.settings.media_filter.label().to_owned());
                    }
                    if self.last_roots.len() > 1 {
                        extras.push(if self.last_roots.len() == 2 {
                            "2 folders".to_owned()
                        } else {
                            format!("{} folders", self.last_roots.len())
                        });
                    }
                    if let Some(secs) = self.settings.auto_deal_secs {
                        extras.push(format!("Auto {secs}s"));
                    }
                    if wide {
                        for extra in &extras {
                            ui.label(
                                RichText::new(format!("· {extra}"))
                                    .font(theme::bold_font(theme::TYPE_BADGE))
                                    .color(MUTED),
                            );
                        }
                    } else if !extras.is_empty() {
                        let summary = extras.join(" · ");
                        let (dot_rect, dot_resp) =
                            ui.allocate_exact_size(vec2(8.0, 8.0), Sense::hover());
                        ui.painter().circle_filled(dot_rect.center(), 3.0, ACCENT);
                        ui.label(
                            RichText::new(summary.clone())
                                .font(theme::bold_font(theme::TYPE_BADGE))
                                .color(MUTED),
                        )
                        .on_hover_text(summary);
                        let _ = dot_resp;
                    }
                }
                None => {
                    ui.label(
                        RichText::new("Waiting for media")
                            .font(theme::bold_font(theme::TYPE_UI))
                            .color(MUTED),
                    );
                }
            }

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                let fullscreen = ctx.input(|input| input.viewport().fullscreen.unwrap_or(false));
                let fs_text = if wide {
                    Some(if fullscreen {
                        "Exit full screen"
                    } else {
                        "Full screen"
                    })
                } else {
                    None
                };
                let fs_size = if wide {
                    vec2(if fullscreen { 126.0 } else { 108.0 }, 28.0)
                } else {
                    vec2(28.0, 28.0)
                };
                let fullscreen_response = icon_ghost_button(
                    ui,
                    IconKind::Fullscreen(fullscreen),
                    fs_text,
                    fullscreen,
                    "Toggle fullscreen (F)",
                    fs_size,
                )
                .on_hover_text("Toggle fullscreen (F)");
                if fullscreen_response.clicked() {
                    fullscreen_response.surrender_focus();
                    ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(!fullscreen));
                }

                if self.current_path().is_some() {
                    let skip_btn = widgets::ghost_button(ui, "Skip")
                        .on_hover_text("Skip for this session (X)");
                    if skip_btn.clicked() {
                        skip_btn.surrender_focus();
                        self.exclude_current(ctx);
                    }
                }

                ui.scope(|ui| {
                    ui.spacing_mut().slider_width = if wide { 76.0 } else { 56.0 };
                    ui.spacing_mut().interact_size.y = 18.0;
                    ui.spacing_mut().slider_rail_height = 4.0;
                    let mut volume = self.settings.volume;
                    let slider = ui.add(
                        egui::Slider::new(&mut volume, 0.0..=1.0)
                            .show_value(false)
                            .trailing_fill(true),
                    );
                    if slider.changed() {
                        self.settings.volume = volume;
                        self.apply_volume();
                    }
                    if slider.drag_stopped() || slider.clicked() || slider.lost_focus() {
                        self.settings.save();
                    }
                    if slider.drag_stopped() || slider.clicked() {
                        slider.surrender_focus();
                    }
                    slider.on_hover_text("Volume (M to mute)");
                    ui.label(
                        RichText::new("VOL")
                            .font(theme::bold_font(theme::TYPE_BADGE))
                            .color(MUTED)
                            .extra_letter_spacing(0.4),
                    );
                });

                let names_text = if wide { "File names" } else { "Names" };
                let names_size = if wide {
                    vec2(108.0, 28.0)
                } else {
                    vec2(72.0, 28.0)
                };
                let names_btn = icon_ghost_button(
                    ui,
                    IconKind::Checkbox(self.settings.show_filenames),
                    Some(names_text),
                    self.settings.show_filenames,
                    "Toggle filename overlay",
                    names_size,
                )
                .on_hover_text("Toggle filename overlay");
                if names_btn.clicked() {
                    names_btn.surrender_focus();
                    self.settings.show_filenames = !self.settings.show_filenames;
                    self.settings.save();
                }
            });
        });
    }

    fn primary_label(&self) -> &'static str {
        if self.scan.is_some() {
            "Scanning…"
        } else if self.pending.is_some()
            || (self.pending_video.is_some() && self.current_video.is_none())
        {
            "Shuffling…"
        } else if self.library.is_empty() {
            "Choose a folder"
        } else if self.history.next().is_some() {
            "Deal the next one"
        } else if self.round.as_ref().is_some_and(Round::is_complete) {
            "Start a new round"
        } else if self.round.as_ref().is_none_or(|round| round.dealt == 0) {
            "Deal the first one"
        } else {
            "Deal the next one"
        }
    }

    fn hint_text(&self) -> &'static str {
        if self.scan.is_some() {
            "Looking through the folder…"
        } else if self.pending.is_some() {
            "Pick a card, any card…"
        } else if self.pending_video.is_some() {
            if self.current_video.is_some() {
                "Buffering the seek…"
            } else {
                "Pick a card, any card…"
            }
        } else if self.library.is_empty() {
            "Drop a folder anywhere · Photos + videos"
        } else if let Some(video) = &self.current_video {
            if video.is_paused() {
                "Click to play · Drag to seek · M mute · R restart · Space next"
            } else {
                "Click to pause · Drag to seek · M mute · R restart · Space next"
            }
        } else if self.round.as_ref().is_some_and(Round::is_complete) {
            "Every item got its moment · Start a new round for a fresh shuffle"
        } else if self
            .current
            .as_ref()
            .is_some_and(|photo| photo.animation.is_some())
        {
            "Space / → next · ← back · P pause · F full screen · ? shortcuts"
        } else {
            "Space / → next · ← back · F full screen · ? shortcuts"
        }
    }

    fn update_fullscreen_chrome(&mut self, ctx: &egui::Context) -> bool {
        let (fullscreen, pointer_pos, pointer_down, has_key_or_scroll, hovering_files, screen) =
            ctx.input(|input| {
                let any_active_event = input.events.iter().any(|ev| {
                    matches!(
                        ev,
                        egui::Event::Key { pressed: true, .. }
                            | egui::Event::MouseWheel { .. }
                            | egui::Event::PointerButton { pressed: true, .. }
                    )
                });
                (
                    input.viewport().fullscreen.unwrap_or(false),
                    input.pointer.hover_pos(),
                    input.pointer.any_down(),
                    any_active_event,
                    !input.raw.hovered_files.is_empty(),
                    input.content_rect(),
                )
            });

        if !fullscreen {
            self.last_pointer_activity = Instant::now();
            self.last_pointer_pos = pointer_pos;
            return true;
        }

        let moved = pointer_pos.is_some() && pointer_pos != self.last_pointer_pos;
        if moved {
            self.last_pointer_pos = pointer_pos;
        }
        if moved || pointer_down || has_key_or_scroll {
            self.last_pointer_activity = Instant::now();
        }

        let on_chrome = pointer_pos
            .is_some_and(|p| self.chrome_block_rects.iter().any(|rect| rect.contains(p)));
        let in_edge_zone =
            on_chrome || pointer_pos.is_some_and(|p| p.y < 68.0 || p.y > screen.bottom() - 140.0);
        let force_show = self.library.is_empty()
            || self.scan.is_some()
            || self.pending.is_some()
            || self.pending_video.is_some()
            || self.show_options_dialog
            || self.show_ffmpeg_dialog
            || self.show_shortcuts_dialog
            || self.last_skipped.is_some()
            || hovering_files
            || in_edge_zone;

        let elapsed = self.last_pointer_activity.elapsed();
        if force_show || elapsed < FULLSCREEN_CHROME_IDLE {
            if !force_show {
                ctx.request_repaint_after(
                    FULLSCREEN_CHROME_IDLE
                        .saturating_sub(elapsed)
                        .max(Duration::from_millis(50)),
                );
            }
            true
        } else {
            false
        }
    }

    fn stage(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, fullscreen_clean: bool) {
        let margin = if fullscreen_clean {
            Margin::same(12)
        } else {
            Margin {
                left: 24,
                right: 24,
                top: 6,
                bottom: 6,
            }
        };
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(BG).inner_margin(margin))
            .show(ui, |ui| {
                let modal_open = self.show_options_dialog
                    || self.show_ffmpeg_dialog
                    || self.show_shortcuts_dialog;
                let pointer_on_chrome = ctx
                    .input(|input| input.pointer.interact_pos())
                    .is_some_and(|pointer| {
                        self.chrome_block_rects
                            .iter()
                            .any(|rect| rect.contains(pointer))
                    });
                // Dedicated Auto-Deal countdown strip placed strictly ABOVE the stage card
                // so it never overlaps media, corner marks, filename chips, or toast pills.
                if let Some(secs) = self.settings.auto_deal_secs
                    && self.current_path().is_some()
                    && !self.library.is_empty()
                {
                    let (strip, _) =
                        ui.allocate_exact_size(vec2(ui.available_width(), 4.0), Sense::hover());
                    let track = strip.shrink2(vec2(16.0, 0.0));
                    let strip_painter = ui.painter();
                    strip_painter.rect_filled(track, CornerRadius::same(99), BORDER);
                    let paused = self.show_options_dialog
                        || self.show_ffmpeg_dialog
                        || self.show_shortcuts_dialog
                        || self
                            .current_video
                            .as_ref()
                            .is_some_and(|v| !v.ended || v.scrubbing || self.settings.loop_videos);
                    let frac = self.auto_deal_deadline.map_or(0.0, |deadline| {
                        (deadline
                            .saturating_duration_since(Instant::now())
                            .as_secs_f32()
                            / secs as f32)
                            .clamp(0.0, 1.0)
                    });
                    if frac > 0.0 {
                        let fill_color = if paused { theme::MUTED_DIM } else { ACCENT };
                        let fill = egui::Rect::from_min_size(
                            track.min,
                            vec2(track.width() * frac, track.height()),
                        );
                        strip_painter.rect_filled(fill, CornerRadius::same(99), fill_color);
                    }
                    if !paused && frac > 0.0 {
                        ctx.request_repaint_after(Duration::from_millis(60));
                    }
                    ui.add_space(6.0);
                }

                let stage_sense = if modal_open {
                    Sense::hover()
                } else {
                    Sense::click()
                };
                let (card, stage_resp) = ui.allocate_exact_size(ui.available_size(), stage_sense);
                if card.height() < 120.0 {
                    return;
                }

                // Double-click photo or empty stage to toggle fullscreen (skip on video so clicks play/pause cleanly).
                if !modal_open
                    && !pointer_on_chrome
                    && self.current_video.is_none()
                    && stage_resp.double_clicked()
                {
                    let fullscreen = ctx.input(|i| i.viewport().fullscreen.unwrap_or(false));
                    ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(!fullscreen));
                }

                let ambient = if self.settings.ambient_glow {
                    self.current.as_ref().and_then(|c| c.ambient_color)
                } else {
                    None
                };
                let border_color = match ambient {
                    Some(c) => theme::lerp_color(BORDER, c, 0.24),
                    None => BORDER,
                };
                let painter = ui.painter_at(card);
                painter.rect(
                    card,
                    CornerRadius::same(20),
                    CARD,
                    Stroke::new(1.0_f32, border_color),
                    StrokeKind::Inside,
                );
                if let Some(c) = ambient {
                    // Calm, understated edge tint inside the stage card.
                    let glow_inner = egui::Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), 10);
                    let glow_outer = egui::Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), 18);
                    painter.rect_filled(card.shrink(1.0), CornerRadius::same(19), glow_inner);
                    painter.rect_stroke(
                        card.shrink(2.0),
                        CornerRadius::same(18),
                        Stroke::new(1.5_f32, glow_outer),
                        StrokeKind::Inside,
                    );
                }
                theme::corner_marks(&painter, card);

                let buffering = self.pending_video.is_some() && self.current_video.is_some();
                if let Some(scan) = &self.scan {
                    let time = ctx.input(|input| input.time) as f32;
                    let found = scan.found.load(Ordering::Relaxed);
                    let elapsed = scan.started.elapsed().as_secs_f32();
                    draw_scanning(
                        &painter,
                        card,
                        found,
                        elapsed,
                        time,
                        self.settings.reduce_motion,
                    );
                    let cancel_rect = egui::Rect::from_center_size(
                        pos2(card.center().x, card.center().y + 94.0),
                        vec2(140.0, 36.0),
                    );
                    let cancel = ui
                        .scope_builder(egui::UiBuilder::new().max_rect(cancel_rect), |ui| {
                            secondary_button(ui, "Cancel", cancel_rect.size())
                        })
                        .inner;
                    if !modal_open && cancel.clicked() {
                        cancel.surrender_focus();
                        self.cancel_scan(ctx);
                    }
                } else if self.pending.is_some() || (self.pending_video.is_some() && !buffering) {
                    let time = ctx.input(|input| input.time) as f32;
                    draw_loading(
                        &painter,
                        card,
                        time,
                        self.pending_video.is_some(),
                        self.settings.reduce_motion,
                    );
                } else if let Some(video) = &self.current_video {
                    let badge = self.subfolder_badge(&video.path);
                    let action = draw_video(
                        ui,
                        &painter,
                        card,
                        video,
                        MediaOverlayOpts {
                            show_filename: self.settings.show_filenames,
                            subfolder_label: badge.as_deref(),
                            reduced_motion: self.settings.reduce_motion,
                            interactive: !modal_open && !pointer_on_chrome,
                        },
                        buffering,
                        &self.restart_icon,
                    );
                    if let Some(action) = action {
                        match action {
                            VideoAction::TogglePause => {
                                if let Some(video) = self.current_video.as_mut() {
                                    video.toggle_pause();
                                    ctx.request_repaint();
                                }
                            }
                            VideoAction::Replay => self.replay_video(ctx),
                            VideoAction::BeginScrub(target) => {
                                if let Some(video) = self.current_video.as_mut() {
                                    video.begin_scrub(target);
                                    ctx.request_repaint();
                                }
                            }
                            VideoAction::UpdateScrub(target) => {
                                if let Some(video) = self.current_video.as_mut() {
                                    video.update_scrub(target);
                                    ctx.request_repaint();
                                }
                            }
                            VideoAction::CommitScrub(target) => {
                                self.seek_video(ctx, target);
                            }
                        }
                    }
                } else if let Some(current) = &self.current {
                    let badge = self.subfolder_badge(&current.path);
                    draw_photo(
                        ui,
                        &painter,
                        card,
                        current,
                        MediaOverlayOpts {
                            show_filename: self.settings.show_filenames,
                            subfolder_label: badge.as_deref(),
                            reduced_motion: self.settings.reduce_motion,
                            interactive: !modal_open,
                        },
                        ctx,
                    );
                } else {
                    let image_count = self
                        .library
                        .iter()
                        .filter(|path| loader::is_image_file(path))
                        .count();
                    let video_count = self
                        .library
                        .iter()
                        .filter(|path| loader::is_video_file(path))
                        .count();
                    let recent_dirs: Vec<PathBuf> = if self.library.is_empty() {
                        self.existing_recent_folders
                            .iter()
                            .take(3)
                            .cloned()
                            .collect()
                    } else {
                        Vec::new()
                    };
                    draw_empty(
                        &painter,
                        card,
                        self.library.len(),
                        image_count,
                        video_count,
                        self.round.as_ref(),
                        !recent_dirs.is_empty(),
                    );
                    if !recent_dirs.is_empty() {
                        let row_rect = egui::Rect::from_center_size(
                            pos2(card.center().x, card.center().y + 84.0),
                            vec2((card.width() - 80.0).min(560.0), 34.0),
                        );
                        let mut picked_folder = None;
                        ui.scope_builder(egui::UiBuilder::new().max_rect(row_rect), |ui| {
                            ui.centered_and_justified(|ui| {
                                ui.horizontal_wrapped(|ui| {
                                    ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
                                    for folder in &recent_dirs {
                                        let label = folder
                                            .file_name()
                                            .and_then(|name| name.to_str())
                                            .map(|name| theme::truncate_middle(name, 22))
                                            .unwrap_or_else(|| "Folder".to_owned());
                                        let resp = recent_chip_button(ui, &label)
                                            .on_hover_text(platform::display_path(folder));
                                        if !modal_open && resp.clicked() {
                                            resp.surrender_focus();
                                            picked_folder = Some(folder.clone());
                                        }
                                    }
                                });
                            });
                        });
                        if let Some(folder) = picked_folder {
                            self.start_scan(vec![folder], ctx);
                        }
                    }
                }

                // Floating Undo-skip chip & toast notices
                let mut notice_top = 18.0;
                if let Some(skipped) = &self.last_skipped {
                    let now = Instant::now();
                    if now >= skipped.expires_at {
                        self.last_skipped = None;
                    } else {
                        let remaining = (skipped.expires_at - now).as_secs_f32();
                        let name = skipped.name.clone();
                        if dialogs::draw_undo_chip(ui, &painter, card, &name, remaining) {
                            self.undo_skip(ctx);
                        }
                        notice_top = 60.0;
                    }
                }

                dialogs::draw_notice(&mut self.notice, &painter, card, ctx, notice_top);
            });
    }

    fn render_dialogs(&mut self, ctx: &egui::Context) {
        if self.show_ffmpeg_dialog {
            match dialogs::draw_ffmpeg_dialog(ctx) {
                FfmpegDialogAction::None => {}
                FfmpegDialogAction::Close => {
                    self.show_ffmpeg_dialog = false;
                    self.pending_ffmpeg_roots = None;
                }
                FfmpegDialogAction::Configured(path) => {
                    video::set_custom_ffmpeg(Some(path.clone()));
                    self.settings.ffmpeg_path = Some(path);
                    self.settings.save();
                    self.show_ffmpeg_dialog = false;
                    self.ffmpeg_available = video::is_available();
                    let roots = self
                        .pending_ffmpeg_roots
                        .take()
                        .filter(|roots| !roots.is_empty())
                        .unwrap_or_else(|| self.last_roots.clone());
                    if !roots.is_empty() {
                        self.start_scan(roots, ctx);
                    }
                }
                FfmpegDialogAction::Invalid => {
                    self.notify(
                        ctx,
                        NoticeKind::Error,
                        "That file doesn't look like a working ffmpeg executable.".to_owned(),
                    );
                }
            }
        }

        let has_current = self.current_path().is_some();
        let current_is_photo = self.current.is_some();
        let has_round = self.round.is_some();
        let reduced_motion = self.settings.reduce_motion;
        match dialogs::draw_options_drawer(
            ctx,
            self.show_options_dialog,
            &mut self.reset_round_armed,
            &mut self.settings,
            &self.last_roots,
            &self.existing_recent_folders,
            self.ffmpeg_available,
            reduced_motion,
            has_current,
            current_is_photo,
            has_round,
        ) {
            OptionsAction::None => {}
            OptionsAction::Close => {
                self.show_options_dialog = false;
                self.reset_round_armed = false;
            }
            OptionsAction::FilterChanged => self.reapply_filter(ctx),
            OptionsAction::SettingsChanged => {
                if !self.settings.resume_round {
                    SavedRound::clear();
                }
                self.settings.save();
                self.reset_auto_deal();
            }
            OptionsAction::ResetRound => {
                self.show_options_dialog = false;
                self.reset_round_armed = false;
                self.reset_round(ctx);
            }
            OptionsAction::OpenFolder(folder) => {
                self.show_options_dialog = false;
                self.reset_round_armed = false;
                self.start_scan(vec![folder], ctx);
            }
            OptionsAction::AddFolder => {
                self.show_options_dialog = false;
                self.reset_round_armed = false;
                self.open_add_folder(ctx);
            }
            OptionsAction::RescanFolder => {
                self.show_options_dialog = false;
                self.reset_round_armed = false;
                let roots = self.last_roots.clone();
                if roots.is_empty() {
                    self.notify(ctx, NoticeKind::Info, "No folder to rescan yet.".to_owned());
                } else {
                    self.start_scan(roots, ctx);
                }
            }
            OptionsAction::RemoveFolder(folder) => {
                self.show_options_dialog = false;
                self.reset_round_armed = false;
                self.remove_folder(&folder, ctx);
            }
            OptionsAction::RevealCurrent => {
                self.show_options_dialog = false;
                self.reset_round_armed = false;
                self.reveal_current(ctx);
            }
            OptionsAction::CopyPhoto => {
                self.show_options_dialog = false;
                self.reset_round_armed = false;
                self.copy_current_photo(ctx);
            }
            OptionsAction::ExcludeCurrent => {
                self.show_options_dialog = false;
                self.reset_round_armed = false;
                self.exclude_current(ctx);
            }
            OptionsAction::OpenFfmpegDialog => {
                self.show_options_dialog = false;
                self.reset_round_armed = false;
                self.show_ffmpeg_dialog = true;
            }
            OptionsAction::OpenShortcuts => {
                self.show_options_dialog = false;
                self.reset_round_armed = false;
                self.show_shortcuts_dialog = true;
            }
        }

        if self.show_shortcuts_dialog && dialogs::draw_shortcuts_dialog(ctx) {
            self.show_shortcuts_dialog = false;
        }
    }
}

impl eframe::App for PhotoRoulette {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.poll_scan(&ctx);
        self.poll_preload();
        self.poll_copy(&ctx);
        self.poll_image_load(&ctx);
        self.poll_video_load(&ctx);
        if self.deal_after_failure
            && self.pending.is_none()
            && self.pending_video.is_none()
            && self.scan.is_none()
            && !self.library.is_empty()
        {
            self.deal_after_failure = false;
            self.deal_next(&ctx);
        }
        self.maybe_start_preload();
        self.update_current_media(&ctx);
        self.update_auto_deal(&ctx);
        self.track_window_geometry(&ctx);
        self.handle_input(&ctx);

        let show_chrome = self.update_fullscreen_chrome(&ctx);
        let fullscreen = ctx.input(|input| input.viewport().fullscreen.unwrap_or(false));
        if !fullscreen {
            self.chrome_block_rects.clear();
            if show_chrome {
                self.top_bar(ui, &ctx);
                self.bottom_bar(ui, &ctx);
            }
            self.stage(ui, &ctx, false);
        } else {
            let modal_open =
                self.show_options_dialog || self.show_ffmpeg_dialog || self.show_shortcuts_dialog;
            let chrome_alpha = if self.settings.reduce_motion {
                if show_chrome { 1.0 } else { 0.0 }
            } else {
                ctx.animate_bool_with_time(egui::Id::unique("fullscreen-chrome"), show_chrome, 0.18)
            };
            self.stage(ui, &ctx, true);
            if modal_open {
                self.chrome_block_rects.clear();
            } else if chrome_alpha > 0.002 {
                self.floating_chrome(&ctx, chrome_alpha);
                if chrome_alpha < 0.998 {
                    ctx.request_repaint();
                }
            } else if show_chrome {
                ctx.request_repaint();
            } else {
                self.chrome_block_rects.clear();
            }
        }
        dialogs::draw_drop_overlay(&ctx);
        self.render_dialogs(&ctx);
        self.smoke_test_tick(&ctx);
    }

    fn on_exit(&mut self) {
        if self.smoke_test.is_none() {
            if self.geometry_dirty {
                self.settings.save();
            }
            self.persist_session();
        }
        if let Some(video) = self.current_video.as_ref() {
            video.cancel.store(true, Ordering::Relaxed);
        }
        if let Some(video) = self.pending_video.as_ref() {
            video.cancel.store(true, Ordering::Relaxed);
        }
        if let Some(scan) = self.scan.take() {
            scan.cancel.store(true, Ordering::Relaxed);
        }
        self.pending_video = None;
        self.pending = None;
        self.current_video = None;
        self.current = None;
        video::shutdown_all();
        loader::cleanup_temp_files();
    }
}

fn app_icon() -> egui::IconData {
    let image = image::load_from_memory(include_bytes!("../assets/PhotoRoulette-256.png"))
        .expect("the bundled app icon should be valid")
        .into_rgba8();

    egui::IconData {
        width: image.width(),
        height: image.height(),
        rgba: image.into_raw(),
    }
}

fn main() -> eframe::Result {
    let (initial_paths, smoke_test) = match cli::parse_args(std::env::args().skip(1)) {
        Ok(CliAction::PrintHelp) => {
            cli::print_help();
            return Ok(());
        }
        Ok(CliAction::PrintVersion) => {
            println!("photo-roulette {}", env!("CARGO_PKG_VERSION"));
            return Ok(());
        }
        Ok(CliAction::Run {
            initial_paths,
            smoke_test,
        }) => (initial_paths, smoke_test),
        Err(message) => {
            eprintln!("{message}\n");
            cli::print_help();
            std::process::exit(2);
        }
    };

    let settings = Settings::load();
    let mut viewport = egui::ViewportBuilder::default()
        .with_inner_size(settings.window_size.unwrap_or([1000.0, 780.0]))
        .with_min_inner_size([860.0, 640.0])
        .with_icon(app_icon());
    if !smoke_test {
        let window_size = settings.window_size.unwrap_or([1000.0, 780.0]);
        if let Some([x, y]) = settings.window_pos
            && platform::window_rect_visible([x, y], window_size)
        {
            viewport = viewport.with_position(pos2(x, y));
        }
        if settings.window_maximized {
            viewport = viewport.with_maximized(true);
        }
    }

    let options = eframe::NativeOptions {
        viewport,
        persist_window: false,
        ..Default::default()
    };

    eframe::run_native(
        "Photo Roulette",
        options,
        Box::new(move |cc| {
            Ok(Box::new(PhotoRoulette::new(
                cc,
                initial_paths,
                smoke_test,
                settings,
            )))
        }),
    )
}
