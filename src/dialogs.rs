//! Overlays, toast notices, FFmpeg setup dialog, and options window.

use std::path::PathBuf;
use std::time::Duration;

use eframe::egui::{
    self, Align2, Color32, CornerRadius, Id, LayerId, Order, RichText, Stroke, StrokeKind, pos2,
    vec2,
};

use crate::settings::{MediaFilter, Settings};
use crate::theme::{self, ACCENT, BORDER, MUTED, MUTED_DIM, TEXT};
use crate::video;
use crate::widgets::{chip_button, fade_color, secondary_button, text_button};

#[derive(Clone, Copy)]
pub(crate) enum NoticeKind {
    Info,
    Error,
}

pub(crate) struct Notice {
    pub(crate) text: String,
    pub(crate) kind: NoticeKind,
    pub(crate) until: f64,
}

pub(crate) enum FfmpegDialogAction {
    None,
    Close,
    Configured(PathBuf),
    Invalid,
}

pub(crate) enum OptionsAction {
    None,
    FilterChanged,
    SettingsChanged,
    ResetRound,
    OpenFolder(PathBuf),
    RevealCurrent,
    CopyPhoto,
    ExcludeCurrent,
    OpenFfmpegDialog,
}

pub(crate) fn draw_notice(
    notice: &mut Option<Notice>,
    painter: &egui::Painter,
    card: egui::Rect,
    ctx: &egui::Context,
) {
    let now = ctx.input(|input| input.time);
    let Some(current) = notice.as_ref() else {
        return;
    };

    if now >= current.until {
        *notice = None;
        return;
    }

    let fade = ((current.until - now) / 0.45).clamp(0.0, 1.0) as f32;
    let (background, border, foreground) = match current.kind {
        NoticeKind::Info => (
            Color32::from_rgb(25, 25, 34),
            BORDER,
            Color32::from_rgb(238, 235, 229),
        ),
        NoticeKind::Error => (
            Color32::from_rgb(48, 23, 30),
            Color32::from_rgb(118, 49, 64),
            Color32::from_rgb(255, 199, 209),
        ),
    };

    let font = theme::body_font(12.0);
    let galley = painter.layout_no_wrap(current.text.clone(), font, fade_color(foreground, fade));
    let size = galley.size() + vec2(24.0, 12.0);
    let rect = egui::Rect::from_center_size(
        pos2(card.center().x, card.top() + 20.0 + size.y * 0.5),
        size,
    );

    painter.rect(
        rect,
        CornerRadius::same(9),
        fade_color(background, fade),
        Stroke::new(1.0_f32, fade_color(border, fade)),
        StrokeKind::Inside,
    );
    painter.galley(
        rect.min + vec2(12.0, 6.0),
        galley,
        fade_color(foreground, fade),
    );

    ctx.request_repaint_after(Duration::from_millis(50));
}

pub(crate) fn draw_drop_overlay(ctx: &egui::Context) {
    let hovering = ctx.input(|input| !input.raw.hovered_files.is_empty());
    if !hovering {
        return;
    }

    let screen = ctx.content_rect();
    let painter = ctx.layer_painter(LayerId::new(Order::Foreground, Id::unique("drop-overlay")));
    painter.rect_filled(
        screen,
        CornerRadius::ZERO,
        Color32::from_rgba_unmultiplied(8, 8, 12, 228),
    );

    let inner = screen.shrink(26.0);
    painter.rect(
        inner,
        CornerRadius::same(24),
        Color32::from_rgba_unmultiplied(255, 77, 109, 16),
        Stroke::new(2.0_f32, ACCENT),
        StrokeKind::Inside,
    );

    let center = screen.center();
    painter.text(
        center - vec2(0.0, 26.0),
        Align2::CENTER_CENTER,
        "DROP THE EVIDENCE",
        theme::display_font(34.0),
        TEXT,
    );
    painter.text(
        center + vec2(0.0, 20.0),
        Align2::CENTER_CENTER,
        "A folder, or a pile of photos and videos. We'll take it from there.",
        theme::body_font(14.0),
        MUTED,
    );
    painter.text(
        center + vec2(0.0, 44.0),
        Align2::CENTER_CENTER,
        "JPG · PNG · HEIC · WEBP · MP4 · MOV · WMV · and a few more",
        theme::body_font(10.5),
        MUTED_DIM,
    );

    ctx.request_repaint();
}

pub(crate) fn draw_ffmpeg_dialog(ctx: &egui::Context) -> FfmpegDialogAction {
    let mut open = true;
    let mut action = FfmpegDialogAction::None;

    egui::Window::new("VIDEO NEEDS FFMPEG")
        .open(&mut open)
        .collapsible(false)
        .resizable(false)
        .anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0))
        .show(ctx, |ui| {
            ui.set_max_width(440.0);
            ui.add_space(4.0);
            ui.label(
                RichText::new("Videos are decoded by ffmpeg. Photos already work without it.")
                    .font(theme::body_font(13.0))
                    .color(TEXT),
            );
            ui.add_space(8.0);
            ui.label(
                RichText::new(video::install_hint())
                    .font(theme::body_font(12.0))
                    .color(MUTED),
            );
            ui.add_space(14.0);

            ui.horizontal(|ui| {
                let locate = secondary_button(ui, "LOCATE FFMPEG…", vec2(190.0, 38.0));
                if locate.clicked() {
                    locate.surrender_focus();
                    let picked = rfd::FileDialog::new()
                        .set_title("Choose the ffmpeg executable")
                        .pick_file();
                    if let Some(path) = picked {
                        if video::validate_ffmpeg(&path) {
                            action = FfmpegDialogAction::Configured(path);
                        } else {
                            action = FfmpegDialogAction::Invalid;
                        }
                    }
                }

                ui.hyperlink_to(
                    RichText::new("DOWNLOAD FFMPEG")
                        .font(theme::bold_font(10.5))
                        .color(ACCENT),
                    "https://ffmpeg.org/download.html",
                );
            });

            ui.add_space(8.0);
            let close_btn = text_button(ui, "NOT NOW");
            if close_btn.clicked() {
                close_btn.surrender_focus();
                action = FfmpegDialogAction::Close;
            }
        });

    if !open && matches!(action, FfmpegDialogAction::None) {
        FfmpegDialogAction::Close
    } else {
        action
    }
}

pub(crate) fn draw_options_dialog(
    ctx: &egui::Context,
    open_state: &mut bool,
    settings: &mut Settings,
    has_current: bool,
    current_is_photo: bool,
    has_round: bool,
) -> OptionsAction {
    let mut open = *open_state;
    let mut action = OptionsAction::None;

    egui::Window::new("OPTIONS")
        .open(&mut open)
        .collapsible(false)
        .resizable(false)
        .anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0))
        .show(ctx, |ui| {
            ui.set_min_width(360.0);
            ui.set_max_width(420.0);

            ui.label(
                RichText::new("MEDIA FILTER")
                    .font(theme::bold_font(10.0))
                    .color(MUTED)
                    .extra_letter_spacing(1.0),
            );
            ui.horizontal(|ui| {
                for filter in [MediaFilter::All, MediaFilter::Photos, MediaFilter::Videos] {
                    if chip_button(ui, filter.label(), settings.media_filter == filter).clicked()
                        && settings.media_filter != filter
                    {
                        settings.media_filter = filter;
                        action = OptionsAction::FilterChanged;
                    }
                }
            });

            ui.add_space(8.0);
            ui.label(
                RichText::new("AUTO-DEAL TIMER")
                    .font(theme::bold_font(10.0))
                    .color(MUTED)
                    .extra_letter_spacing(1.0),
            );
            ui.horizontal(|ui| {
                for (label, value) in [
                    ("OFF", None),
                    ("5S", Some(5)),
                    ("10S", Some(10)),
                    ("15S", Some(15)),
                ] {
                    if chip_button(ui, label, settings.auto_deal_secs == value).clicked()
                        && settings.auto_deal_secs != value
                    {
                        settings.auto_deal_secs = value;
                        action = OptionsAction::SettingsChanged;
                    }
                }
            });

            ui.add_space(8.0);
            if ui
                .checkbox(
                    &mut settings.dramatic_suspense,
                    RichText::new("Dramatic shuffle suspense")
                        .font(theme::body_font(12.5))
                        .color(TEXT),
                )
                .changed()
            {
                action = OptionsAction::SettingsChanged;
            }
            if ui
                .checkbox(
                    &mut settings.loop_videos,
                    RichText::new("Loop videos automatically")
                        .font(theme::body_font(12.5))
                        .color(TEXT),
                )
                .changed()
            {
                action = OptionsAction::SettingsChanged;
            }
            if ui
                .checkbox(
                    &mut settings.resume_round,
                    RichText::new("Resume unfinished round on relaunch")
                        .font(theme::body_font(12.5))
                        .color(TEXT),
                )
                .changed()
            {
                action = OptionsAction::SettingsChanged;
            }

            if has_current {
                ui.add_space(10.0);
                ui.separator();
                ui.add_space(6.0);
                ui.label(
                    RichText::new("CURRENT ITEM")
                        .font(theme::bold_font(10.0))
                        .color(MUTED)
                        .extra_letter_spacing(1.0),
                );
                ui.horizontal_wrapped(|ui| {
                    if chip_button(ui, "REVEAL (E)", false).clicked() {
                        action = OptionsAction::RevealCurrent;
                    }
                    if current_is_photo && chip_button(ui, "COPY PHOTO (C)", false).clicked() {
                        action = OptionsAction::CopyPhoto;
                    }
                    if chip_button(ui, "SKIP FOR SESSION (X)", false).clicked() {
                        action = OptionsAction::ExcludeCurrent;
                    }
                });
            }

            let existing_recent: Vec<PathBuf> = settings
                .recent_folders
                .iter()
                .filter(|path| path.is_dir())
                .cloned()
                .collect();
            if !existing_recent.is_empty() {
                ui.add_space(10.0);
                ui.separator();
                ui.add_space(6.0);
                ui.label(
                    RichText::new("RECENT FOLDERS")
                        .font(theme::bold_font(10.0))
                        .color(MUTED)
                        .extra_letter_spacing(1.0),
                );
                for folder in existing_recent.iter().take(5) {
                    let display = folder
                        .file_name()
                        .and_then(|name| name.to_str())
                        .map(|name| theme::truncate_middle(name, 38))
                        .unwrap_or_else(|| folder.display().to_string());
                    let button = ui
                        .add(
                            egui::Button::new(
                                RichText::new(display)
                                    .font(theme::body_font(12.0))
                                    .color(TEXT),
                            )
                            .frame(false),
                        )
                        .on_hover_text(folder.display().to_string());
                    if button.clicked() {
                        action = OptionsAction::OpenFolder(folder.clone());
                    }
                }
            }

            ui.add_space(10.0);
            ui.separator();
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if has_round && text_button(ui, "RESET ROUND").clicked() {
                    action = OptionsAction::ResetRound;
                }
                if text_button(ui, "LOCATE FFMPEG…").clicked() {
                    action = OptionsAction::OpenFfmpegDialog;
                }
            });
        });

    *open_state = open;
    action
}
