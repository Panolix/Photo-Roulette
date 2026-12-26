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
    self, Align, CornerRadius, Layout, Margin, RichText, Sense, Stroke, StrokeKind, pos2, vec2,
};

use cli::CliAction;
use deck::Round;
use dialogs::{FfmpegDialogAction, Notice, NoticeKind, OptionsAction};
use history::History;
use loader::LoadedPhoto;
use player::{
    AnimationState, CurrentPhoto, CurrentVideo, LoadIntent, PendingLoad, PendingVideo, VideoAction,
    draw_photo, draw_video,
};
use settings::{MediaFilter, SavedRound, Settings};
use theme::{ACCENT, BG, BORDER, CARD, CARD_BACK, GOOD, MUTED, MUTED_DIM, TEXT};
use widgets::{
    display_name, draw_empty, draw_loading, draw_scanning, primary_button, secondary_button,
    text_button,
};

/// A little bit of suspense is half the fun.
const MIN_SUSPENSE: Duration = Duration::from_millis(720);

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
    settings: Settings,
    last_volume: f32,
    history: History,
    scan: Option<ScanState>,
    last_roots: Vec<PathBuf>,
    show_ffmpeg_dialog: bool,
    show_options_dialog: bool,
    notice: Option<Notice>,
    restart_icon: egui::TextureHandle,
    auto_deal_deadline: Option<Instant>,
    geometry_dirty: bool,
    last_geometry_save: Instant,
    smoke_test: Option<SmokeTest>,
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
        let last_volume = if settings.volume > 0.01 {
            settings.volume
        } else {
            0.85
        };
        let startup_roots = if smoke_test || !initial_paths.is_empty() {
            initial_paths
        } else {
            settings
                .last_folder
                .as_ref()
                .filter(|path| path.exists())
                .cloned()
                .into_iter()
                .collect()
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
            settings,
            last_volume,
            history: History::default(),
            scan: None,
            last_roots: Vec::new(),
            show_ffmpeg_dialog: false,
            show_options_dialog: false,
            notice: None,
            restart_icon,
            auto_deal_deadline: None,
            geometry_dirty: false,
            last_geometry_save: Instant::now(),
            smoke_test,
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
        if self.smoke_test.is_some() || !self.settings.resume_round {
            return;
        }
        let Some(folder) = self.active_folder().map(Path::to_path_buf) else {
            return;
        };
        self.flush_round_elapsed();
        let Some(round) = self.round.clone() else {
            return;
        };
        if round.is_complete() {
            SavedRound::clear();
            return;
        }
        let saved = SavedRound {
            folder,
            media_filter: self.settings.media_filter,
            last_shown: self.last_shown.clone(),
            round,
        };
        saved.save();
    }

    fn start_scan(&mut self, roots: Vec<PathBuf>, ctx: &egui::Context) {
        if roots.is_empty() {
            return;
        }

        if let Some(scan) = self.scan.take() {
            scan.cancel.store(true, Ordering::Relaxed);
        }
        if let Some(video) = self.current_video.as_mut() {
            video.pause();
        }
        self.pending = None;
        self.pending_video = None;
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
        let ffmpeg_ok = video::is_available();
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
        let skipped_videos = if video::is_available() {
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
                self.show_ffmpeg_dialog = true;
            }
            return;
        }

        self.last_roots = roots;
        self.all_library = all;
        self.excluded_paths.clear();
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
        self.auto_deal_deadline = None;

        let mut resumed = false;
        if self.smoke_test.is_none()
            && self.settings.resume_round
            && let Some(folder) = self.active_folder()
            && let Some(saved) = SavedRound::load()
            && saved.folder == folder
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
        if library.skipped_transcoded > 0 && !video::is_available() {
            message.push_str(" HEIC/AVIF needs ffmpeg on this platform.");
            self.show_ffmpeg_dialog = true;
        }
        self.notify(ctx, NoticeKind::Info, message);

        if self.smoke_test.is_none()
            && let Some(folder) = self.active_folder().map(Path::to_path_buf)
        {
            self.settings.record_recent_folder(folder);
            self.settings.save();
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
        self.start_round();
        self.auto_deal_deadline = None;
        SavedRound::clear();
        self.notify(ctx, NoticeKind::Info, "Fresh round shuffled.".to_owned());
        ctx.request_repaint();
    }

    fn deal(&mut self, ctx: &egui::Context) {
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
        let intent = LoadIntent {
            counts_as_dealt: false,
            record_history: false,
            history_pos: Some(pos),
        };
        self.load_path(path, intent, 0.0, ctx);
    }

    fn exclude_current(&mut self, ctx: &egui::Context) {
        let Some(path) = self.current_path().map(Path::to_path_buf) else {
            return;
        };
        let name = display_name(&path);
        self.excluded_paths.insert(path.clone());
        self.library.retain(|item| item != &path);
        self.history.remove(&path);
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
        } else {
            self.notify(
                ctx,
                NoticeKind::Info,
                format!("Skipped {name} for this session."),
            );
            self.persist_session();
            self.deal(ctx);
        }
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

        let image = photo
            .current_frame_image()
            .map(Ok)
            .unwrap_or_else(|| loader::load_photo(&photo.path).map(|loaded| loaded.image));
        match image {
            Ok(color_image) => {
                ctx.copy_image(color_image);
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
    }

    fn load_path(
        &mut self,
        path: PathBuf,
        intent: LoadIntent,
        start_offset: f64,
        ctx: &egui::Context,
    ) {
        self.current = None;
        self.current_video = None;
        self.auto_deal_deadline = None;

        if loader::is_video_file(&path) {
            match PendingVideo::start(path.clone(), intent, start_offset, None, None) {
                Ok(pending) => self.pending_video = Some(pending),
                Err(error) => {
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
            self.pending = Some(PendingLoad {
                path: path.clone(),
                generation: self.generation,
                started: Instant::now(),
                result: None,
                intent,
            });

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

        ctx.request_repaint();
    }

    fn handle_media_failure(&mut self, path: PathBuf, error: String, ctx: &egui::Context) {
        eprintln!("Photo Roulette: could not open {}: {error}", path.display());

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

        match result {
            Ok(loaded) => {
                let texture = ctx.load_texture(
                    format!("photo:{}", pending.path.display()),
                    loaded.image,
                    egui::TextureOptions::LINEAR
                        .with_mipmap_mode(Some(egui::TextureFilter::Linear)),
                );
                let animation = loaded.animation.map(AnimationState::new);

                self.current = Some(CurrentPhoto {
                    texture,
                    path: pending.path.clone(),
                    revealed_at: Instant::now(),
                    animation,
                });
                self.apply_load_intent(&pending.path, false, intent);
                self.last_shown = Some(pending.path);
                self.reset_auto_deal();
                self.persist_session();

                ctx.request_repaint();
            }
            Err(error) => {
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
        if let Some(error) = pending.error.take() {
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

        self.current_video = Some(CurrentVideo {
            texture,
            path: pending.path.clone(),
            duration: info.duration,
            rx,
            cancel,
            started_at: now,
            next_frame_due: now + Duration::from_secs_f64(1.0 / 30.0),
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
            Ok(pending) => {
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
            Ok(pending) => {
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
        if self.smoke_test.is_some()
            || self.scan.is_some()
            || self.pending.is_some()
            || self.pending_video.is_some()
            || self.show_ffmpeg_dialog
            || self.show_options_dialog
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
        if escape && (self.show_options_dialog || self.show_ffmpeg_dialog) {
            self.show_options_dialog = false;
            self.show_ffmpeg_dialog = false;
            return;
        }

        // Ignore stage shortcuts while a modal dialog is open.
        if self.show_ffmpeg_dialog || self.show_options_dialog {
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

        if previous_key && !focused {
            self.previous(ctx);
        }

        if (seek_left || seek_right)
            && self.pending.is_none()
            && let Some(video) = &self.current_video
            && !video.scrubbing
        {
            let delta = if seek_left { -5.0 } else { 5.0 };
            self.seek_video(ctx, video.elapsed() + delta);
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
                left: 30,
                right: 30,
                top: 18,
                bottom: 10,
            }))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 2.0;
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 0.0;
                            ui.label(
                                RichText::new("PHOTO ")
                                    .font(theme::display_font(30.0))
                                    .color(TEXT)
                                    .extra_letter_spacing(0.6),
                            );
                            ui.label(
                                RichText::new("ROULETTE")
                                    .font(theme::display_font(30.0))
                                    .color(ACCENT)
                                    .extra_letter_spacing(0.6),
                            );
                        });
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(
                                    "Deal the evidence. Photos and videos, one at a time.",
                                )
                                .font(theme::body_font(13.0))
                                .color(MUTED),
                            );
                            ui.label(
                                RichText::new(format!("v{}", env!("CARGO_PKG_VERSION")))
                                    .font(theme::bold_font(9.0))
                                    .color(MUTED_DIM),
                            );
                        });
                    });

                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let label = if self.library.is_empty() {
                            "IMPORT FOLDER"
                        } else {
                            "CHANGE FOLDER"
                        };
                        let response = secondary_button(ui, label, vec2(158.0, 40.0));
                        if response.clicked() {
                            response.surrender_focus();
                            self.open_import(ctx);
                        }
                    });
                });
            });
    }

    fn bottom_bar(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        egui::Panel::bottom("bottom-bar")
            .resizable(false)
            .show_separator_line(false)
            .frame(egui::Frame::NONE.fill(BG).inner_margin(Margin {
                left: 30,
                right: 30,
                top: 10,
                bottom: 18,
            }))
            .show(ui, |ui| {
                self.draw_status_row(ui, ctx);
                ui.add_space(10.0);

                ui.vertical_centered(|ui| {
                    let enabled = self.scan.is_none()
                        && self.pending.is_none()
                        && self.pending_video.is_none();
                    let can_go_back = self.history.can_go_back();
                    let label = self.primary_label();
                    ui.horizontal(|ui| {
                        let row_width = 104.0 + ui.spacing().item_spacing.x + 400.0;
                        ui.add_space(((ui.available_width() - row_width) * 0.5).max(0.0));
                        let back = ui.add_enabled_ui(can_go_back, |ui| {
                            secondary_button(ui, "‹ BACK", vec2(104.0, 56.0))
                        });
                        if back.inner.clicked() {
                            back.inner.surrender_focus();
                            self.previous(ctx);
                        }
                        let response = primary_button(ui, label, vec2(400.0, 56.0), enabled);
                        if response.clicked() {
                            response.surrender_focus();
                            self.deal(ctx);
                        }
                    });

                    ui.add_space(6.0);
                    ui.label(
                        RichText::new(self.hint_text())
                            .font(theme::body_font(11.0))
                            .color(MUTED)
                            .extra_letter_spacing(0.5),
                    );
                });
            });
    }

    fn draw_status_row(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        ui.horizontal(|ui| {
            match &self.round {
                Some(round) => {
                    let complete = round.is_complete()
                        && self.pending.is_none()
                        && (self.pending_video.is_none() || self.current_video.is_some());
                    let label = if complete {
                        format!("ROUND {} COMPLETE", round.number)
                    } else {
                        format!("ROUND {}", round.number)
                    };
                    ui.label(
                        RichText::new(label)
                            .font(theme::bold_font(10.5))
                            .color(if complete { GOOD } else { ACCENT })
                            .extra_letter_spacing(1.4),
                    );
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new(format!("{} / {} DEALT", round.dealt, round.total))
                            .font(theme::bold_font(10.5))
                            .color(TEXT)
                            .extra_letter_spacing(0.7),
                    );
                    if self.settings.media_filter != MediaFilter::All {
                        ui.label(
                            RichText::new(format!("· {}", self.settings.media_filter.label()))
                                .font(theme::bold_font(10.0))
                                .color(MUTED),
                        );
                    }
                    if let Some(secs) = self.settings.auto_deal_secs {
                        ui.label(
                            RichText::new(format!("· AUTO {secs}S"))
                                .font(theme::bold_font(10.0))
                                .color(MUTED),
                        );
                    }
                }
                None => {
                    ui.label(
                        RichText::new("WAITING FOR MEDIA")
                            .font(theme::bold_font(10.5))
                            .color(MUTED)
                            .extra_letter_spacing(1.4),
                    );
                }
            }

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let fullscreen = ctx.input(|input| input.viewport().fullscreen.unwrap_or(false));
                let fullscreen_label = if fullscreen {
                    "EXIT FULL SCREEN"
                } else {
                    "FULL SCREEN"
                };
                let fullscreen_response = text_button(ui, fullscreen_label);
                if fullscreen_response.clicked() {
                    fullscreen_response.surrender_focus();
                    ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(!fullscreen));
                }

                ui.add_space(6.0);

                let options_btn = text_button(ui, "OPTIONS");
                if options_btn.clicked() {
                    options_btn.surrender_focus();
                    self.show_options_dialog = !self.show_options_dialog;
                }

                ui.add_space(8.0);

                ui.scope(|ui| {
                    ui.spacing_mut().slider_width = 84.0;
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
                    slider.on_hover_text("Volume (M to mute)");
                    ui.label(
                        RichText::new("VOL")
                            .font(theme::bold_font(10.0))
                            .color(MUTED)
                            .extra_letter_spacing(1.0),
                    );
                });

                ui.add_space(8.0);

                ui.scope(|ui| {
                    let widgets = &mut ui.style_mut().visuals.widgets;
                    for widget in [
                        &mut widgets.inactive,
                        &mut widgets.hovered,
                        &mut widgets.active,
                    ] {
                        widget.corner_radius = CornerRadius::same(4);
                    }
                    let response = ui.checkbox(
                        &mut self.settings.show_filenames,
                        RichText::new("SHOW FILE NAMES")
                            .font(theme::bold_font(10.0))
                            .color(MUTED)
                            .extra_letter_spacing(1.0),
                    );
                    if response.clicked() {
                        response.surrender_focus();
                        self.settings.save();
                    }
                });
            });
        });
    }

    fn primary_label(&self) -> &'static str {
        if self.scan.is_some() {
            "SCANNING…"
        } else if self.pending.is_some()
            || (self.pending_video.is_some() && self.current_video.is_none())
        {
            "SHUFFLING…"
        } else if self.library.is_empty() {
            "CHOOSE A FOLDER"
        } else if self.history.next().is_some() {
            "DEAL THE NEXT ONE"
        } else if self.round.as_ref().is_some_and(Round::is_complete) {
            "START A NEW ROUND"
        } else if self.round.as_ref().is_none_or(|round| round.dealt == 0) {
            "DEAL THE FIRST ONE"
        } else {
            "DEAL THE NEXT ONE"
        }
    }

    fn hint_text(&self) -> &'static str {
        if self.scan.is_some() {
            "LOOKING THROUGH THE FOLDER…"
        } else if self.pending.is_some() {
            "PICK A CARD, ANY CARD"
        } else if self.pending_video.is_some() {
            if self.current_video.is_some() {
                "BUFFERING THE SEEK…"
            } else {
                "PICK A CARD, ANY CARD"
            }
        } else if self.library.is_empty() {
            "DROP A FOLDER ANYWHERE · PHOTOS + VIDEOS"
        } else if let Some(video) = &self.current_video {
            if video.is_paused() {
                "CLICK VIDEO TO PLAY · DRAG TO SEEK · M MUTE · R RESTART · SPACE NEXT"
            } else {
                "CLICK VIDEO TO PAUSE · DRAG TO SEEK · M MUTE · R RESTART · SPACE NEXT"
            }
        } else if self.round.as_ref().is_some_and(Round::is_complete) {
            "EVERY ITEM GOT ITS MOMENT · NEW ROUND = FRESH SHUFFLE"
        } else {
            "SPACE NEXT · BACKSPACE BACK · E REVEAL · C COPY · X SKIP · F FULL SCREEN"
        }
    }

    fn stage(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(BG).inner_margin(Margin {
                left: 30,
                right: 30,
                top: 10,
                bottom: 10,
            }))
            .show(ui, |ui| {
                let (card, _) = ui.allocate_exact_size(ui.available_size(), Sense::hover());
                if card.height() < 120.0 {
                    return;
                }

                let painter = ui.painter_at(card);
                painter.rect(
                    card,
                    CornerRadius::same(22),
                    CARD,
                    Stroke::new(1.0_f32, BORDER),
                    StrokeKind::Inside,
                );
                theme::corner_marks(&painter, card);

                let buffering = self.pending_video.is_some() && self.current_video.is_some();
                if let Some(scan) = &self.scan {
                    let time = ctx.input(|input| input.time) as f32;
                    let found = scan.found.load(Ordering::Relaxed);
                    let elapsed = scan.started.elapsed().as_secs_f32();
                    draw_scanning(&painter, card, found, elapsed, time);
                    let cancel_rect = egui::Rect::from_center_size(
                        pos2(card.center().x, card.center().y + 94.0),
                        vec2(150.0, 38.0),
                    );
                    let cancel = ui.put(
                        cancel_rect,
                        egui::Button::new(
                            RichText::new("CANCEL")
                                .font(theme::bold_font(10.5))
                                .extra_letter_spacing(1.0),
                        )
                        .fill(CARD_BACK)
                        .stroke(Stroke::new(1.0_f32, BORDER)),
                    );
                    if cancel.clicked() {
                        cancel.surrender_focus();
                        self.cancel_scan(ctx);
                    }
                } else if self.pending.is_some() || (self.pending_video.is_some() && !buffering) {
                    let time = ctx.input(|input| input.time) as f32;
                    draw_loading(&painter, card, time, self.pending_video.is_some());
                } else if let Some(video) = &self.current_video {
                    let action = draw_video(
                        ui,
                        &painter,
                        card,
                        video,
                        self.settings.show_filenames,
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
                    draw_photo(
                        ui,
                        &painter,
                        card,
                        current,
                        self.settings.show_filenames,
                        ctx,
                    );
                } else {
                    draw_empty(&painter, card, self.library.len(), self.round.as_ref());
                }

                dialogs::draw_notice(&mut self.notice, &painter, card, ctx);
            });
    }

    fn render_dialogs(&mut self, ctx: &egui::Context) {
        if self.show_ffmpeg_dialog {
            match dialogs::draw_ffmpeg_dialog(ctx) {
                FfmpegDialogAction::None => {}
                FfmpegDialogAction::Close => {
                    self.show_ffmpeg_dialog = false;
                }
                FfmpegDialogAction::Configured(path) => {
                    video::set_custom_ffmpeg(Some(path.clone()));
                    self.settings.ffmpeg_path = Some(path);
                    self.settings.save();
                    self.show_ffmpeg_dialog = false;
                    let roots = self.last_roots.clone();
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

        if self.show_options_dialog {
            let has_current = self.current_path().is_some();
            let current_is_photo = self.current.is_some();
            let has_round = self.round.is_some();
            match dialogs::draw_options_dialog(
                ctx,
                &mut self.show_options_dialog,
                &mut self.settings,
                has_current,
                current_is_photo,
                has_round,
            ) {
                OptionsAction::None => {}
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
                    self.reset_round(ctx);
                }
                OptionsAction::OpenFolder(folder) => {
                    self.show_options_dialog = false;
                    self.start_scan(vec![folder], ctx);
                }
                OptionsAction::RevealCurrent => {
                    self.show_options_dialog = false;
                    self.reveal_current(ctx);
                }
                OptionsAction::CopyPhoto => {
                    self.show_options_dialog = false;
                    self.copy_current_photo(ctx);
                }
                OptionsAction::ExcludeCurrent => {
                    self.show_options_dialog = false;
                    self.exclude_current(ctx);
                }
                OptionsAction::OpenFfmpegDialog => {
                    self.show_options_dialog = false;
                    self.show_ffmpeg_dialog = true;
                }
            }
        }
    }
}

impl eframe::App for PhotoRoulette {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.poll_scan(&ctx);
        self.poll_image_load(&ctx);
        self.poll_video_load(&ctx);
        self.update_current_media(&ctx);
        self.update_auto_deal(&ctx);
        self.track_window_geometry(&ctx);
        self.handle_input(&ctx);

        self.top_bar(ui, &ctx);
        self.bottom_bar(ui, &ctx);
        self.stage(ui, &ctx);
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
        if let Some([x, y]) = settings.window_pos {
            viewport = viewport.with_position(pos2(x, y));
        }
        if settings.window_maximized {
            viewport = viewport.with_maximized(true);
        }
    }

    let options = eframe::NativeOptions {
        viewport,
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
