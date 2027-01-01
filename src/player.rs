use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, TryRecvError};
use std::time::{Duration, Instant};

use eframe::egui::{self, Color32, CornerRadius, Sense, Stroke, StrokeKind, pos2, vec2};

use crate::loader::{AnimationFrame, LoadedPhoto};
use crate::theme::{self, ACCENT, ACCENT_HOVER, TEXT};
use crate::video::{self, TempAudio};
use crate::widgets::{format_duration, paint_focus_ring};

const REVEAL_SECONDS: f32 = 0.24;

#[derive(Clone, Copy)]
pub(crate) enum VideoAction {
    TogglePause,
    Replay,
    BeginScrub(f64),
    UpdateScrub(f64),
    CommitScrub(f64),
}

#[derive(Clone, Copy)]
pub(crate) struct MediaOverlayOpts<'a> {
    pub(crate) show_filename: bool,
    pub(crate) subfolder_label: Option<&'a str>,
    pub(crate) reduced_motion: bool,
    pub(crate) interactive: bool,
}

#[derive(Clone, Copy, Default)]
pub(crate) struct LoadIntent {
    pub(crate) counts_as_dealt: bool,
    pub(crate) record_history: bool,
    pub(crate) history_pos: Option<usize>,
}

pub(crate) struct AnimationState {
    frames: Vec<AnimationFrame>,
    index: usize,
    next_frame_at: Instant,
    paused: bool,
}

impl AnimationState {
    pub(crate) fn new(frames: Vec<AnimationFrame>) -> Self {
        let first_delay = frames
            .first()
            .map_or(Duration::from_millis(100), |frame| frame.delay);
        Self {
            frames,
            index: 0,
            next_frame_at: Instant::now() + first_delay,
            paused: false,
        }
    }

    pub(crate) fn is_paused(&self) -> bool {
        self.paused
    }

    pub(crate) fn toggle_pause(&mut self) {
        self.paused = !self.paused;
        if !self.paused {
            let delay = self
                .frames
                .get(self.index)
                .map_or(Duration::from_millis(100), |frame| frame.delay);
            self.next_frame_at = Instant::now() + delay;
        }
    }

    pub(crate) fn current_image(&self) -> Option<&Arc<egui::ColorImage>> {
        self.frames.get(self.index).map(|frame| &frame.image)
    }

    pub(crate) fn update(&mut self, texture: &mut egui::TextureHandle, ctx: &egui::Context) {
        if self.frames.len() <= 1 || self.paused {
            return;
        }
        let now = Instant::now();
        if now >= self.next_frame_at {
            self.index = (self.index + 1) % self.frames.len();
            let frame = &self.frames[self.index];
            texture.set(Arc::clone(&frame.image), egui::TextureOptions::LINEAR);
            self.next_frame_at = now + frame.delay;
        }
        let remaining = self.next_frame_at.saturating_duration_since(now);
        ctx.request_repaint_after(remaining.max(Duration::from_millis(16)));
    }
}

pub(crate) struct CurrentPhoto {
    pub(crate) texture: egui::TextureHandle,
    pub(crate) path: PathBuf,
    pub(crate) revealed_at: Instant,
    pub(crate) animation: Option<AnimationState>,
    pub(crate) ambient_color: Option<Color32>,
}

impl CurrentPhoto {
    pub(crate) fn update(&mut self, ctx: &egui::Context) {
        if let Some(animation) = self.animation.as_mut() {
            animation.update(&mut self.texture, ctx);
        }
    }

    pub(crate) fn toggle_animation_pause(&mut self) -> bool {
        if let Some(animation) = self.animation.as_mut() {
            animation.toggle_pause();
            true
        } else {
            false
        }
    }

    pub(crate) fn is_animation_paused(&self) -> bool {
        self.animation
            .as_ref()
            .is_some_and(AnimationState::is_paused)
    }

    pub(crate) fn current_frame_image(&self) -> Option<egui::ColorImage> {
        self.animation
            .as_ref()
            .and_then(AnimationState::current_image)
            .map(|image| image.as_ref().clone())
    }
}

pub(crate) struct PendingLoad {
    pub(crate) path: PathBuf,
    pub(crate) generation: u64,
    pub(crate) started: Instant,
    pub(crate) result: Option<Result<LoadedPhoto, String>>,
    pub(crate) intent: LoadIntent,
    pub(crate) previous_playing: bool,
}

pub(crate) struct PendingVideo {
    pub(crate) path: PathBuf,
    pub(crate) started: Instant,
    pub(crate) rx: Option<Receiver<video::VideoMessage>>,
    pub(crate) cancel: Arc<AtomicBool>,
    pub(crate) info: Option<video::VideoInfo>,
    pub(crate) first_frame: Option<egui::ColorImage>,
    pub(crate) error: Option<String>,
    pub(crate) ended: bool,
    pub(crate) intent: LoadIntent,
    pub(crate) start_offset: f64,
    pub(crate) previous_playing: bool,
}

impl PendingVideo {
    pub(crate) fn start(
        path: PathBuf,
        intent: LoadIntent,
        start_offset: f64,
        cached_audio: Option<Arc<TempAudio>>,
        cached_duration: Option<f64>,
    ) -> Result<Self, String> {
        let load = video::start(path.clone(), start_offset, cached_audio, cached_duration)?;
        Ok(Self {
            path,
            started: Instant::now(),
            rx: Some(load.rx),
            cancel: load.cancel,
            info: None,
            first_frame: None,
            error: None,
            ended: false,
            intent,
            start_offset,
            previous_playing: false,
        })
    }
}

impl Drop for PendingVideo {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

pub(crate) struct CurrentVideo {
    pub(crate) texture: egui::TextureHandle,
    pub(crate) path: PathBuf,
    pub(crate) duration: Option<f64>,
    pub(crate) rx: Receiver<video::VideoMessage>,
    pub(crate) cancel: Arc<AtomicBool>,
    pub(crate) started_at: Instant,
    pub(crate) revealed_at: Option<Instant>,
    pub(crate) next_frame_due: Instant,
    pub(crate) drop_frames: u32,
    pub(crate) base_offset: f64,
    pub(crate) ended: bool,
    pub(crate) paused_at: Option<Instant>,
    pub(crate) scrubbing: bool,
    pub(crate) scrub_target: Option<f64>,
    pub(crate) error: Option<String>,
    pub(crate) audio: Option<video::AudioPlayer>,
    pub(crate) audio_cache: Option<Arc<TempAudio>>,
}

impl CurrentVideo {
    pub(crate) fn update(&mut self, ctx: &egui::Context) {
        if self.ended || self.paused_at.is_some() {
            return;
        }

        let now = Instant::now();
        let frame_duration = Duration::from_secs_f64(1.0 / 30.0);
        let mut newest_frame = None;

        // When audio is active, keep frame timing anchored to the audio clock so
        // decoder hiccups don't drift or fast-forward past the soundtrack.
        // Because `play_audio` seeks the decoder source before appending,
        // `audio.position()` measures time elapsed since `base_offset`.
        let target_due = if let Some(audio) = &self.audio {
            let audio_elapsed = audio.position().as_secs_f64();
            let wall_elapsed = now.saturating_duration_since(self.started_at).as_secs_f64();
            let effective = if !audio.is_empty() && audio_elapsed > 0.01 {
                audio_elapsed
            } else {
                wall_elapsed
            };
            self.started_at + Duration::from_secs_f64(effective)
        } else {
            now
        };

        // When playback falls significantly behind (seek, resize, or CPU hiccup),
        // discard stale decoded frames instead of sliding the presentation clock
        // forward and leaving video permanently delayed behind audio.
        let behind = target_due.saturating_duration_since(self.next_frame_due);
        if behind > Duration::from_millis(250) {
            let frames = (behind.as_secs_f64() / frame_duration.as_secs_f64()).ceil() as u32;
            self.drop_frames = self.drop_frames.saturating_add(frames);
            self.next_frame_due = target_due;
        }

        loop {
            let dropping = self.drop_frames > 0;
            if !dropping && target_due < self.next_frame_due {
                break;
            }
            match self.rx.try_recv() {
                Ok(video::VideoMessage::Frame(image)) => {
                    if self.drop_frames > 0 {
                        self.drop_frames -= 1;
                    } else {
                        newest_frame = Some(image);
                        self.next_frame_due += frame_duration;
                    }
                }
                Ok(video::VideoMessage::End) => {
                    self.ended = true;
                    break;
                }
                Ok(video::VideoMessage::Error(error)) => {
                    self.error = Some(error);
                    self.ended = true;
                    break;
                }
                Ok(video::VideoMessage::Ready(_)) => {}
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    self.ended = true;
                    break;
                }
            }
        }

        if let Some(image) = newest_frame {
            self.texture.set(image, egui::TextureOptions::LINEAR);
        }

        if !self.ended {
            ctx.request_repaint_after(Duration::from_millis(16));
        }
    }

    pub(crate) fn elapsed(&self) -> f64 {
        if let Some(audio) = &self.audio {
            let pos = audio.position().as_secs_f64();
            if pos > 0.01 {
                return self.base_offset + pos;
            }
        }
        self.base_offset
            + self
                .paused_at
                .unwrap_or_else(Instant::now)
                .saturating_duration_since(self.started_at)
                .as_secs_f64()
    }

    pub(crate) fn is_paused(&self) -> bool {
        self.paused_at.is_some()
    }

    pub(crate) fn toggle_pause(&mut self) {
        if self.ended || self.scrubbing {
            return;
        }

        let now = Instant::now();
        if let Some(paused_at) = self.paused_at.take() {
            let pause_duration = now.saturating_duration_since(paused_at);
            self.started_at += pause_duration;
            self.next_frame_due += pause_duration;
            if let Some(audio) = &self.audio {
                audio.resume();
            }
        } else {
            self.paused_at = Some(now);
            if let Some(audio) = &self.audio {
                audio.pause();
            }
        }
    }

    pub(crate) fn pause(&mut self) {
        if self.paused_at.is_none() {
            self.paused_at = Some(Instant::now());
            if let Some(audio) = &self.audio {
                audio.pause();
            }
        }
    }

    pub(crate) fn begin_scrub(&mut self, target: f64) {
        self.pause();
        self.scrubbing = true;
        self.scrub_target = Some(target);
    }

    pub(crate) fn update_scrub(&mut self, target: f64) {
        if self.scrubbing {
            self.scrub_target = Some(target);
        }
    }

    pub(crate) fn cancel_scrub(&mut self) {
        self.scrubbing = false;
        self.scrub_target = None;
    }

    pub(crate) fn set_volume(&self, volume: f32) {
        if let Some(audio) = &self.audio {
            audio.set_volume(volume);
        }
    }

    pub(crate) fn stop_audio(&mut self) {
        self.audio = None;
    }
}

impl Drop for CurrentVideo {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
        self.stop_audio();
    }
}

/// Shared shadow, rounded image, and crisp hairline border for photo & video stages.
fn draw_media_card(
    ui: &mut egui::Ui,
    painter: &egui::Painter,
    card: egui::Rect,
    texture: &egui::TextureHandle,
    elapsed_since_reveal: f32,
) -> Option<(egui::Rect, f32)> {
    let reveal = (elapsed_since_reveal / REVEAL_SECONDS).clamp(0.0, 1.0);
    let eased = 1.0 - (1.0 - reveal).powi(3);

    let texture_size = texture.resolution();
    if texture_size[0] == 0 || texture_size[1] == 0 {
        return None;
    }
    let aspect = texture_size[0] as f32 / texture_size[1] as f32;
    let container = card.shrink2(vec2(30.0, 26.0));
    let fitted = theme::fit_rect(container, aspect);
    let scale = 0.992 + 0.008 * eased;
    let rect = egui::Rect::from_center_size(fitted.center(), fitted.size() * scale);
    let alpha = (eased * 255.0).round() as u8;

    let shadow = egui::epaint::Shadow {
        offset: [0, 12],
        blur: 34,
        spread: 0,
        color: Color32::from_black_alpha((eased * 130.0) as u8),
    };
    painter.add(shadow.as_shape(rect, CornerRadius::same(10)));

    egui::Image::new(egui::load::SizedTexture::new(
        texture.id(),
        texture.resolution_vec2(),
    ))
    .corner_radius(10)
    .tint(Color32::from_white_alpha(alpha))
    .paint_at(ui, rect);

    painter.rect_stroke(
        rect,
        CornerRadius::same(10),
        Stroke::new(1.0_f32, Color32::from_white_alpha((eased * 38.0) as u8)),
        StrokeKind::Inside,
    );

    Some((rect, reveal))
}

fn truncate_to_width(
    painter: &egui::Painter,
    text: &str,
    font: egui::FontId,
    max_width: f32,
) -> String {
    if max_width <= 0.0 {
        return String::new();
    }
    let width_of = |candidate: &str| {
        painter
            .layout_no_wrap(candidate.to_owned(), font.clone(), TEXT)
            .size()
            .x
    };
    if width_of(text) <= max_width {
        return text.to_owned();
    }
    let count = text.chars().count();
    let mut low = 1usize;
    let mut high = count;
    let mut best = String::from("…");
    while low <= high {
        let mid = (low + high) / 2;
        let candidate = if mid >= 6 {
            theme::truncate_middle(text, mid)
        } else {
            "…".to_owned()
        };
        if width_of(&candidate) <= max_width {
            best = candidate;
            low = mid + 1;
        } else if mid == 1 {
            break;
        } else {
            high = mid - 1;
        }
    }
    best
}

fn draw_filename_chip(
    painter: &egui::Painter,
    rect: egui::Rect,
    path: &std::path::Path,
    fallback: &str,
    bottom_inset: f32,
    max_width: Option<f32>,
) {
    if rect.height() <= 90.0 || rect.width() <= 170.0 {
        return;
    }
    let available = max_width.unwrap_or(rect.width() - 24.0) - 18.0;
    if available < 30.0 {
        return;
    }
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or(fallback);
    let font = theme::body_font(theme::TYPE_BADGE);
    let name = truncate_to_width(painter, name, font.clone(), available);
    let galley = painter.layout_no_wrap(name, font, TEXT);
    let chip = egui::Rect::from_min_size(
        rect.left_bottom() + vec2(12.0, -galley.size().y - bottom_inset),
        vec2(galley.size().x + 18.0, 24.0),
    );
    painter.rect(
        chip,
        CornerRadius::same(7),
        Color32::from_rgba_unmultiplied(
            theme::OVERLAY_DARK.r(),
            theme::OVERLAY_DARK.g(),
            theme::OVERLAY_DARK.b(),
            205,
        ),
        Stroke::new(1.0_f32, Color32::from_white_alpha(28)),
        StrokeKind::Inside,
    );
    painter.galley(
        pos2(chip.left() + 9.0, chip.center().y - galley.size().y * 0.5),
        galley,
        TEXT,
    );
}

fn draw_subfolder_pill(painter: &egui::Painter, anchor: egui::Pos2, max_width: f32, label: &str) {
    if max_width < 60.0 || label.is_empty() {
        return;
    }
    let available = max_width - 18.0;
    let font = theme::bold_font(theme::TYPE_BADGE);
    let display = truncate_to_width(painter, label, font.clone(), available);
    if display.is_empty() {
        return;
    }
    let galley = painter.layout_no_wrap(display, font, TEXT);
    let chip = egui::Rect::from_min_size(anchor, vec2(galley.size().x + 18.0, 24.0));
    painter.rect(
        chip,
        CornerRadius::same(7),
        Color32::from_rgba_unmultiplied(
            theme::OVERLAY_DARK.r(),
            theme::OVERLAY_DARK.g(),
            theme::OVERLAY_DARK.b(),
            200,
        ),
        Stroke::new(1.0_f32, Color32::from_white_alpha(30)),
        StrokeKind::Inside,
    );
    painter.galley(
        pos2(chip.left() + 9.0, chip.center().y - galley.size().y * 0.5),
        galley,
        TEXT,
    );
}

fn overlay_dark_alpha(alpha: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(
        theme::OVERLAY_DARK.r(),
        theme::OVERLAY_DARK.g(),
        theme::OVERLAY_DARK.b(),
        alpha,
    )
}

pub(crate) fn draw_photo(
    ui: &mut egui::Ui,
    painter: &egui::Painter,
    card: egui::Rect,
    current: &CurrentPhoto,
    overlay: MediaOverlayOpts<'_>,
    ctx: &egui::Context,
) {
    let reveal_elapsed = if overlay.reduced_motion {
        REVEAL_SECONDS
    } else {
        current.revealed_at.elapsed().as_secs_f32()
    };
    let Some((rect, reveal)) = draw_media_card(ui, painter, card, &current.texture, reveal_elapsed)
    else {
        return;
    };

    if let Some(label) = overlay.subfolder_label
        && rect.height() > 90.0
    {
        draw_subfolder_pill(
            painter,
            rect.left_top() + vec2(12.0, 12.0),
            rect.width() - 110.0,
            label,
        );
    }

    if current.is_animation_paused() && rect.height() > 90.0 {
        let galley = painter.layout_no_wrap(
            "Paused".to_owned(),
            theme::bold_font(theme::TYPE_BADGE),
            TEXT,
        );
        let size = vec2(galley.size().x + 36.0, 24.0);
        let pill =
            egui::Rect::from_min_size(pos2(rect.right() - 12.0 - size.x, rect.top() + 12.0), size);
        painter.rect(
            pill,
            CornerRadius::same(7),
            overlay_dark_alpha(210),
            Stroke::new(
                1.0_f32,
                Color32::from_rgba_unmultiplied(ACCENT.r(), ACCENT.g(), ACCENT.b(), 120),
            ),
            StrokeKind::Inside,
        );
        theme::draw_pause_icon(
            painter,
            pos2(pill.left() + 14.0, pill.center().y),
            10.0,
            ACCENT,
        );
        painter.galley(
            pos2(pill.left() + 26.0, pill.center().y - galley.size().y * 0.5),
            galley,
            TEXT,
        );
    }

    if overlay.show_filename {
        draw_filename_chip(painter, rect, &current.path, "photo", 22.0, None);
    }

    if reveal < 1.0 {
        ctx.request_repaint();
    }
}

pub(crate) fn draw_video(
    ui: &mut egui::Ui,
    painter: &egui::Painter,
    card: egui::Rect,
    video: &CurrentVideo,
    overlay: MediaOverlayOpts<'_>,
    buffering: bool,
    restart_icon: &egui::TextureHandle,
) -> Option<VideoAction> {
    let reveal_elapsed = if overlay.reduced_motion {
        REVEAL_SECONDS
    } else {
        video
            .revealed_at
            .map_or(REVEAL_SECONDS, |at| at.elapsed().as_secs_f32())
    };
    let (rect, reveal) = draw_media_card(ui, painter, card, &video.texture, reveal_elapsed)?;

    let duration = video.duration.filter(|duration| *duration > 0.0);
    let progress = if video.ended {
        1.0
    } else {
        duration
            .map(|duration| (video.elapsed() / duration).clamp(0.0, 1.0) as f32)
            .unwrap_or(0.0)
    };

    // Video badge with a small play triangle — matched 24px height & 11px font with adjacent pills.
    let label = if video.ended { "Video ended" } else { "Video" };
    let galley =
        painter.layout_no_wrap(label.to_owned(), theme::bold_font(theme::TYPE_BADGE), TEXT);
    let pill = egui::Rect::from_min_size(
        rect.left_top() + vec2(12.0, 12.0),
        vec2(galley.size().x + 30.0, 24.0),
    );
    painter.rect(
        pill,
        CornerRadius::same(7),
        overlay_dark_alpha(205),
        Stroke::new(1.0_f32, Color32::from_white_alpha(32)),
        StrokeKind::Inside,
    );
    let center_y = pill.center().y;
    let triangle_left = pill.left() + 10.0;
    painter.add(egui::Shape::convex_polygon(
        vec![
            pos2(triangle_left, center_y - 4.0),
            pos2(triangle_left, center_y + 4.0),
            pos2(triangle_left + 7.0, center_y),
        ],
        ACCENT,
        Stroke::NONE,
    ));
    painter.galley(
        pos2(pill.left() + 21.0, pill.center().y - galley.size().y * 0.5),
        galley,
        TEXT,
    );

    if let Some(label) = overlay.subfolder_label
        && rect.height() > 90.0
    {
        let x = pill.right() + 8.0;
        let max_w = rect.right() - 12.0 - x;
        draw_subfolder_pill(painter, pos2(x, pill.top()), max_w, label);
    }

    let track = egui::Rect::from_min_max(
        pos2(rect.left() + 14.0, rect.bottom() - 11.0),
        pos2(rect.right() - 14.0, rect.bottom() - 7.0),
    );
    let timeline_hit = egui::Rect::from_min_max(
        pos2(rect.left() + 8.0, rect.bottom() - 28.0),
        pos2(rect.right() - 8.0, rect.bottom() - 2.0),
    );
    let restart_rect = egui::Rect::from_center_size(
        pos2(rect.right() - 28.0, rect.bottom() - 50.0),
        vec2(34.0, 34.0),
    );

    if buffering {
        let galley = painter.layout_no_wrap(
            "Buffering…".to_owned(),
            theme::bold_font(theme::TYPE_BADGE),
            ACCENT,
        );
        let bubble =
            egui::Rect::from_center_size(rect.center(), vec2(galley.size().x + 20.0, 24.0));
        painter.rect(
            bubble,
            CornerRadius::same(7),
            overlay_dark_alpha(225),
            Stroke::new(1.0_f32, Color32::from_white_alpha(32)),
            StrokeKind::Inside,
        );
        painter.galley(
            pos2(
                bubble.left() + 10.0,
                bubble.center().y - galley.size().y * 0.5,
            ),
            galley,
            ACCENT,
        );
        return None;
    }

    let interactive = overlay.interactive;
    let pointer_pos = ui.input(|input| input.pointer.interact_pos());
    let primary_pressed = interactive && ui.input(|input| input.pointer.primary_pressed());
    let primary_down = interactive && ui.input(|input| input.pointer.primary_down());
    let primary_released = interactive && ui.input(|input| input.pointer.primary_released());
    let timeline_hovered = interactive
        && duration.is_some()
        && pointer_pos.is_some_and(|pointer| timeline_hit.contains(pointer));
    let restart_hovered =
        interactive && pointer_pos.is_some_and(|pointer| restart_rect.contains(pointer));
    let target_seconds = |pointer: egui::Pos2| {
        duration.map_or(0.0, |duration| {
            let fraction = ((pointer.x - track.left()) / track.width()).clamp(0.0, 1.0);
            fraction as f64 * duration
        })
    };

    let video_response = ui.interact(
        rect,
        ui.scope_id().with("video-toggle"),
        if interactive {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    let timeline_response = ui.interact(
        timeline_hit,
        ui.scope_id().with("video-timeline"),
        if interactive && duration.is_some() {
            Sense::click_and_drag()
        } else {
            Sense::hover()
        },
    );
    let restart_response = ui.interact(
        restart_rect,
        ui.scope_id().with("video-restart"),
        if interactive {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    let toggle_label = if video.ended {
        "Replay video"
    } else if video.is_paused() {
        "Play video"
    } else {
        "Pause video"
    };
    video_response
        .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, interactive, toggle_label));
    timeline_response.widget_info(|| {
        egui::WidgetInfo::slider(
            interactive && duration.is_some(),
            progress as f64,
            "Video timeline",
        )
    });
    restart_response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::Role::Button, interactive, "Restart video")
    });

    if timeline_hovered || video.scrubbing || video_response.hovered() || restart_hovered {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }

    let mut action = None;

    if interactive
        && primary_pressed
        && let Some(pointer) = pointer_pos
    {
        if duration.is_some() && timeline_hit.contains(pointer) {
            action = Some(VideoAction::BeginScrub(target_seconds(pointer)));
        } else if restart_rect.contains(pointer) {
            action = Some(VideoAction::Replay);
        }
    }

    if action.is_none()
        && interactive
        && video.scrubbing
        && primary_down
        && let Some(pointer) = pointer_pos
    {
        action = Some(VideoAction::UpdateScrub(target_seconds(pointer)));
    }

    if interactive
        && action.is_none()
        && video.scrubbing
        && (primary_released || !primary_down)
        && let Some(target) = video
            .scrub_target
            .or_else(|| pointer_pos.map(target_seconds))
    {
        action = Some(VideoAction::CommitScrub(target));
    }

    if interactive && action.is_none() && restart_response.clicked() {
        action = Some(VideoAction::Replay);
    }

    if interactive
        && action.is_none()
        && timeline_response.has_focus()
        && let Some(duration) = duration
    {
        let step = ui.input(|input| {
            if input.key_pressed(egui::Key::ArrowLeft) && input.modifiers.is_none() {
                Some(-5.0)
            } else if input.key_pressed(egui::Key::ArrowRight) && input.modifiers.is_none() {
                Some(5.0)
            } else {
                None
            }
        });
        if let Some(step) = step {
            action = Some(VideoAction::CommitScrub(
                (video.elapsed() + step).clamp(0.0, duration),
            ));
        }
    }

    if interactive
        && action.is_none()
        && video_response.clicked()
        && !timeline_hovered
        && !restart_hovered
        && !video.scrubbing
    {
        action = Some(if video.ended {
            VideoAction::Replay
        } else {
            VideoAction::TogglePause
        });
    }

    let display_progress = if let (Some(duration), Some(target)) = (duration, video.scrub_target) {
        (target / duration).clamp(0.0, 1.0) as f32
    } else {
        progress
    };
    let display_target = video.scrub_target.unwrap_or_else(|| video.elapsed());

    // Timeline.
    painter.rect_filled(track, CornerRadius::same(2), Color32::from_black_alpha(150));
    if display_progress > 0.0 {
        let filled = egui::Rect::from_min_max(
            track.min,
            pos2(track.left() + track.width() * display_progress, track.max.y),
        );
        painter.rect_filled(filled, CornerRadius::same(2), ACCENT);
    }

    if let Some(duration) = duration {
        let knob_x = track.left() + track.width() * display_progress;
        let knob_radius = if timeline_hovered || video.scrubbing || timeline_response.has_focus() {
            6.0
        } else {
            4.0
        };
        painter.circle_filled(pos2(knob_x, track.center().y), knob_radius, ACCENT);
        painter.circle_stroke(
            pos2(knob_x, track.center().y),
            knob_radius,
            Stroke::new(1.0_f32, Color32::from_white_alpha(170)),
        );

        if timeline_hovered || video.scrubbing || timeline_response.has_focus() {
            let label = format!(
                "{} / {}",
                format_duration(display_target),
                format_duration(duration)
            );
            let galley = painter.layout_no_wrap(label, theme::body_font(theme::TYPE_BADGE), TEXT);
            let bubble_size = galley.size() + vec2(16.0, 8.0);
            let bubble_x = (knob_x - bubble_size.x * 0.5)
                .clamp(rect.left() + 8.0, rect.right() - bubble_size.x - 8.0);
            let bubble = egui::Rect::from_min_size(
                pos2(bubble_x, track.top() - bubble_size.y - 8.0),
                bubble_size,
            );
            painter.rect(
                bubble,
                CornerRadius::same(5),
                overlay_dark_alpha(220),
                Stroke::new(1.0_f32, Color32::from_white_alpha(30)),
                StrokeKind::Inside,
            );
            painter.galley(bubble.min + vec2(8.0, 4.0), galley, TEXT);
        }
    }

    if timeline_response.has_focus() {
        paint_focus_ring(painter, timeline_hit, CornerRadius::same(7), true);
    }

    if overlay.show_filename
        && !timeline_hovered
        && !video.scrubbing
        && !timeline_response.has_focus()
    {
        let max_width = Some((restart_rect.left() - rect.left() - 20.0).max(0.0));
        draw_filename_chip(painter, rect, &video.path, "video", 36.0, max_width);
    }

    // Restart button. No outer ring: the circular arrow is the whole icon.
    let restart_bg = if restart_hovered {
        overlay_dark_alpha(220)
    } else {
        overlay_dark_alpha(130)
    };
    painter.circle_filled(restart_rect.center(), 17.0, restart_bg);
    painter.image(
        restart_icon.id(),
        egui::Rect::from_center_size(restart_rect.center(), vec2(22.0, 22.0)),
        egui::Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
        if restart_hovered || restart_response.has_focus() {
            ACCENT_HOVER
        } else {
            TEXT
        },
    );
    if restart_response.has_focus() {
        painter.circle_stroke(restart_rect.center(), 20.0, Stroke::new(2.0_f32, ACCENT));
    }

    if video_response.has_focus() {
        painter.rect_stroke(
            rect.shrink(3.0),
            CornerRadius::same(9),
            Stroke::new(2.0_f32, ACCENT),
            StrokeKind::Inside,
        );
    }

    // Play/pause button, centered on the video.
    if !video.scrubbing && (video.ended || video.is_paused() || video_response.hovered()) {
        let overlay_center = egui::Rect::from_center_size(rect.center(), vec2(56.0, 56.0));
        painter.circle_filled(
            overlay_center.center(),
            28.0,
            Color32::from_black_alpha(145),
        );

        if video.ended {
            painter.image(
                restart_icon.id(),
                egui::Rect::from_center_size(overlay_center.center(), vec2(30.0, 30.0)),
                egui::Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                TEXT,
            );
        } else if video.is_paused() {
            painter.add(egui::Shape::convex_polygon(
                vec![
                    pos2(
                        overlay_center.center().x - 8.0,
                        overlay_center.center().y - 10.0,
                    ),
                    pos2(
                        overlay_center.center().x - 8.0,
                        overlay_center.center().y + 10.0,
                    ),
                    pos2(overlay_center.center().x + 8.0, overlay_center.center().y),
                ],
                TEXT,
                Stroke::NONE,
            ));
        } else {
            theme::draw_pause_icon(painter, overlay_center.center(), 16.0, TEXT);
        }
    }

    if reveal < 1.0 {
        ui.ctx().request_repaint();
    }

    action
}

#[cfg(test)]
mod tests {
    use super::CurrentVideo;
    use eframe::egui::{self, ColorImage};
    use std::path::PathBuf;
    use std::sync::Arc;
    use std::sync::atomic::AtomicBool;
    use std::sync::mpsc::channel;
    use std::time::{Duration, Instant};

    fn tiny_frame() -> ColorImage {
        ColorImage::from_rgba_unmultiplied([1, 1], &[10, 20, 30, 255])
    }

    #[test]
    fn stall_catch_up_drains_stale_frames_instead_of_delaying_playback() {
        let ctx = egui::Context::default();
        let texture = ctx.load_texture("catch-up-test", tiny_frame(), egui::TextureOptions::LINEAR);
        let (tx, rx) = channel();
        let now = Instant::now();
        let mut video = CurrentVideo {
            texture,
            path: PathBuf::from("clip.mp4"),
            duration: Some(10.0),
            rx,
            cancel: Arc::new(AtomicBool::new(false)),
            started_at: now - Duration::from_secs(1),
            revealed_at: None,
            next_frame_due: now - Duration::from_secs(1),
            drop_frames: 0,
            base_offset: 0.0,
            ended: false,
            paused_at: None,
            scrubbing: false,
            scrub_target: None,
            error: None,
            audio: None,
            audio_cache: None,
        };
        // 30 stale frames cover the one-second lag, plus one current frame.
        for _ in 0..31 {
            tx.send(crate::video::VideoMessage::Frame(tiny_frame()))
                .unwrap();
        }
        video.update(&ctx);
        assert_eq!(video.drop_frames, 0, "stale backlog should be consumed");
        assert!(
            video.rx.try_recv().is_err(),
            "all buffered stale frames should have been drained"
        );
        assert!(
            video.next_frame_due <= Instant::now() + Duration::from_millis(80),
            "presentation clock should be realigned to now, not left behind"
        );
    }

    #[test]
    fn end_and_error_messages_survive_an_active_drop_budget() {
        let ctx = egui::Context::default();
        let texture = ctx.load_texture("drop-end-test", tiny_frame(), egui::TextureOptions::LINEAR);
        let (tx, rx) = channel();
        let now = Instant::now();
        let mut video = CurrentVideo {
            texture,
            path: PathBuf::from("clip.mp4"),
            duration: Some(10.0),
            rx,
            cancel: Arc::new(AtomicBool::new(false)),
            started_at: now - Duration::from_secs(3),
            revealed_at: None,
            next_frame_due: now - Duration::from_secs(3),
            drop_frames: 0,
            base_offset: 0.0,
            ended: false,
            paused_at: None,
            scrubbing: false,
            scrub_target: None,
            error: None,
            audio: None,
            audio_cache: None,
        };
        for _ in 0..4 {
            tx.send(crate::video::VideoMessage::Frame(tiny_frame()))
                .unwrap();
        }
        tx.send(crate::video::VideoMessage::Error("decoder stop".to_owned()))
            .unwrap();
        video.update(&ctx);
        assert!(video.ended);
        assert_eq!(video.error.as_deref(), Some("decoder stop"));
        assert!(video.drop_frames > 0, "test should exercise drop mode");
    }
}
