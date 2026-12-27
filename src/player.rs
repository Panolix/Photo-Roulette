use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, TryRecvError};
use std::time::{Duration, Instant};

use eframe::egui::{self, Color32, CornerRadius, Sense, Stroke, StrokeKind, pos2, vec2};

use crate::loader::{AnimationFrame, LoadedPhoto};
use crate::theme::{self, ACCENT, ACCENT_HOVER, TEXT};
use crate::video::{self, TempAudio};
use crate::widgets::format_duration;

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

    pub(crate) fn current_image(&self) -> Option<&egui::ColorImage> {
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
            texture.set(frame.image.clone(), egui::TextureOptions::LINEAR);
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
            .cloned()
    }
}

pub(crate) struct PendingLoad {
    pub(crate) path: PathBuf,
    pub(crate) generation: u64,
    pub(crate) started: Instant,
    pub(crate) result: Option<Result<LoadedPhoto, String>>,
    pub(crate) intent: LoadIntent,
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
    pub(crate) next_frame_due: Instant,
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
            let effective = if audio_elapsed > 0.01 {
                audio_elapsed
            } else {
                wall_elapsed
            };
            self.started_at + Duration::from_secs_f64(effective)
        } else {
            now
        };

        // Clamp catch-up so a temporary stall drops stale frames cleanly without
        // letting `next_frame_due` lag far behind wall clock.
        if target_due > self.next_frame_due + Duration::from_millis(250) {
            self.next_frame_due = target_due;
        }

        while target_due >= self.next_frame_due {
            match self.rx.try_recv() {
                Ok(video::VideoMessage::Frame(image)) => {
                    newest_frame = Some(image);
                    self.next_frame_due += frame_duration;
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

fn draw_filename_chip(
    painter: &egui::Painter,
    rect: egui::Rect,
    path: &std::path::Path,
    fallback: &str,
    bottom_inset: f32,
) {
    if rect.height() <= 90.0 || rect.width() <= 170.0 {
        return;
    }
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or(fallback);
    let max_chars = (rect.width() / 7.5).clamp(10.0, 48.0) as usize;
    let name = theme::truncate_middle(name, max_chars);
    let galley = painter.layout_no_wrap(name, theme::body_font(theme::TYPE_BADGE), TEXT);
    let chip = egui::Rect::from_min_size(
        rect.left_bottom() + vec2(12.0, -galley.size().y - bottom_inset),
        vec2(galley.size().x + 18.0, 24.0),
    );
    painter.rect(
        chip,
        CornerRadius::same(7),
        Color32::from_rgba_unmultiplied(8, 8, 12, 205),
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
    let max_chars = (max_width / 7.2).clamp(8.0, 32.0) as usize;
    let display = theme::truncate_middle(label, max_chars);
    let galley = painter.layout_no_wrap(display, theme::bold_font(theme::TYPE_BADGE), TEXT);
    let chip = egui::Rect::from_min_size(anchor, vec2(galley.size().x + 18.0, 24.0));
    painter.rect(
        chip,
        CornerRadius::same(7),
        Color32::from_rgba_unmultiplied(8, 8, 12, 200),
        Stroke::new(1.0_f32, Color32::from_white_alpha(30)),
        StrokeKind::Inside,
    );
    painter.galley(
        pos2(chip.left() + 9.0, chip.center().y - galley.size().y * 0.5),
        galley,
        TEXT,
    );
}

pub(crate) fn draw_photo(
    ui: &mut egui::Ui,
    painter: &egui::Painter,
    card: egui::Rect,
    current: &CurrentPhoto,
    overlay: MediaOverlayOpts<'_>,
    ctx: &egui::Context,
) {
    let Some((rect, reveal)) = draw_media_card(
        ui,
        painter,
        card,
        &current.texture,
        current.revealed_at.elapsed().as_secs_f32(),
    ) else {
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
            "❚❚ Paused".to_owned(),
            theme::bold_font(theme::TYPE_BADGE),
            TEXT,
        );
        let size = vec2(galley.size().x + 18.0, 24.0);
        let pill =
            egui::Rect::from_min_size(pos2(rect.right() - 12.0 - size.x, rect.top() + 12.0), size);
        painter.rect(
            pill,
            CornerRadius::same(7),
            Color32::from_rgba_unmultiplied(8, 8, 12, 210),
            Stroke::new(
                1.0_f32,
                Color32::from_rgba_unmultiplied(ACCENT.r(), ACCENT.g(), ACCENT.b(), 120),
            ),
            StrokeKind::Inside,
        );
        painter.galley(
            pos2(pill.left() + 9.0, pill.center().y - galley.size().y * 0.5),
            galley,
            TEXT,
        );
    }

    if overlay.show_filename {
        draw_filename_chip(painter, rect, &current.path, "photo", 22.0);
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
    let (rect, reveal) = draw_media_card(
        ui,
        painter,
        card,
        &video.texture,
        video.started_at.elapsed().as_secs_f32(),
    )?;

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
        Color32::from_rgba_unmultiplied(8, 8, 12, 205),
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

    if buffering {
        let galley = painter.layout_no_wrap(
            "Buffering…".to_owned(),
            theme::bold_font(theme::TYPE_BADGE),
            ACCENT,
        );
        let bubble = egui::Rect::from_center_size(
            pos2(rect.center().x, rect.top() + 24.0),
            vec2(galley.size().x + 20.0, 24.0),
        );
        painter.rect(
            bubble,
            CornerRadius::same(7),
            Color32::from_rgba_unmultiplied(8, 8, 12, 225),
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

    let pointer_pos = ui.input(|input| input.pointer.interact_pos());
    let primary_pressed = ui.input(|input| input.pointer.primary_pressed());
    let primary_down = ui.input(|input| input.pointer.primary_down());
    let primary_released = ui.input(|input| input.pointer.primary_released());
    let timeline_hovered =
        duration.is_some() && pointer_pos.is_some_and(|pointer| timeline_hit.contains(pointer));
    let restart_hovered = pointer_pos.is_some_and(|pointer| restart_rect.contains(pointer));
    let target_seconds = |pointer: egui::Pos2| {
        duration.map_or(0.0, |duration| {
            let fraction = ((pointer.x - track.left()) / track.width()).clamp(0.0, 1.0);
            fraction as f64 * duration
        })
    };

    let video_response = ui.interact(rect, ui.scope_id().with("video-toggle"), Sense::click());
    if timeline_hovered || video.scrubbing || video_response.hovered() || restart_hovered {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }

    let mut action = None;

    if primary_pressed && let Some(pointer) = pointer_pos {
        if duration.is_some() && timeline_hit.contains(pointer) {
            action = Some(VideoAction::BeginScrub(target_seconds(pointer)));
        } else if restart_rect.contains(pointer) {
            action = Some(VideoAction::Replay);
        }
    }

    if action.is_none()
        && video.scrubbing
        && primary_down
        && let Some(pointer) = pointer_pos
    {
        action = Some(VideoAction::UpdateScrub(target_seconds(pointer)));
    }

    if video.scrubbing
        && primary_released
        && let Some(target) = video
            .scrub_target
            .or_else(|| pointer_pos.map(target_seconds))
    {
        action = Some(VideoAction::CommitScrub(target));
    }

    if action.is_none()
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
        let knob_radius = if timeline_hovered || video.scrubbing {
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

        if timeline_hovered || video.scrubbing {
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
                Color32::from_rgba_unmultiplied(8, 8, 12, 220),
                Stroke::new(1.0_f32, Color32::from_white_alpha(30)),
                StrokeKind::Inside,
            );
            painter.galley(bubble.min + vec2(8.0, 4.0), galley, TEXT);
        }
    }

    if overlay.show_filename {
        draw_filename_chip(painter, rect, &video.path, "video", 36.0);
    }

    // Restart button. No outer ring: the circular arrow is the whole icon.
    let restart_bg = if restart_hovered {
        Color32::from_rgba_unmultiplied(8, 8, 12, 220)
    } else {
        Color32::from_rgba_unmultiplied(8, 8, 12, 130)
    };
    painter.circle_filled(restart_rect.center(), 17.0, restart_bg);
    painter.image(
        restart_icon.id(),
        egui::Rect::from_center_size(restart_rect.center(), vec2(22.0, 22.0)),
        egui::Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
        if restart_hovered { ACCENT_HOVER } else { TEXT },
    );

    // Play/pause button, centered on the video.
    if !video.scrubbing && (video.ended || video.is_paused() || video_response.hovered()) {
        let overlay = egui::Rect::from_center_size(rect.center(), vec2(56.0, 56.0));
        painter.circle_filled(overlay.center(), 28.0, Color32::from_black_alpha(145));

        if video.ended {
            painter.image(
                restart_icon.id(),
                egui::Rect::from_center_size(overlay.center(), vec2(30.0, 30.0)),
                egui::Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                TEXT,
            );
        } else if video.is_paused() {
            painter.add(egui::Shape::convex_polygon(
                vec![
                    pos2(overlay.center().x - 8.0, overlay.center().y - 10.0),
                    pos2(overlay.center().x - 8.0, overlay.center().y + 10.0),
                    pos2(overlay.center().x + 8.0, overlay.center().y),
                ],
                TEXT,
                Stroke::NONE,
            ));
        } else {
            let bar_width = 4.0;
            let bar_height = 16.0;
            let gap = 6.0;
            let total_width = bar_width * 2.0 + gap;
            let left = overlay.center().x - total_width * 0.5;
            painter.rect_filled(
                egui::Rect::from_min_size(
                    pos2(left, overlay.center().y - bar_height * 0.5),
                    vec2(bar_width, bar_height),
                ),
                CornerRadius::same(1),
                TEXT,
            );
            painter.rect_filled(
                egui::Rect::from_min_size(
                    pos2(
                        left + bar_width + gap,
                        overlay.center().y - bar_height * 0.5,
                    ),
                    vec2(bar_width, bar_height),
                ),
                CornerRadius::same(1),
                TEXT,
            );
        }
    }

    if reveal < 1.0 {
        ui.ctx().request_repaint();
    }

    action
}
