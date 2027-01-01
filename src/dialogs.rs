//! Overlays, toast notices, undo-skip chip, FFmpeg setup dialog, and slide-over Options drawer.

use std::path::PathBuf;
use std::time::Duration;

use eframe::egui::{
    self, Align2, Color32, CornerRadius, Id, LayerId, Order, Rect, RichText, Sense, Stroke,
    StrokeKind, pos2, vec2,
};

use crate::settings::{MediaFilter, Settings};
use crate::theme::{
    self, ACCENT, BORDER, DANGER, ELEVATED, ELEVATED_DEEP, MUTED, MUTED_DIM, NOTICE_ERROR_BG,
    NOTICE_ERROR_BORDER, NOTICE_ERROR_FG, NOTICE_INFO_BG, NOTICE_INFO_FG, SURFACE, TEXT, TEXT_SOFT,
};
use crate::video;
use crate::widgets::{
    chip_button, close_icon_button, danger_button, fade_color, ghost_button, paint_focus_ring,
    primary_button, row_button, secondary_button,
};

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
    Close,
    FilterChanged,
    SettingsChanged,
    ResetRound,
    AddFolder,
    RescanFolder,
    RemoveFolder(PathBuf),
    OpenFolder(PathBuf),
    RevealCurrent,
    CopyPhoto,
    ExcludeCurrent,
    OpenFfmpegDialog,
    OpenShortcuts,
}

/// Floating top-center pill offering one-click / `Z` undo after skipping an item.
/// Returns `true` if the user clicked the Undo button.
pub(crate) fn draw_undo_chip(
    ui: &mut egui::Ui,
    painter: &egui::Painter,
    card: Rect,
    skipped_name: &str,
    remaining_secs: f32,
) -> bool {
    let fade = (remaining_secs / 0.45).clamp(0.0, 1.0);
    let label = format!("Skipped {skipped_name}");
    let text_galley = painter.layout_no_wrap(
        label,
        theme::body_font(theme::TYPE_UI),
        fade_color(TEXT_SOFT, fade),
    );
    let undo_text = "Z Undo".to_owned();
    let undo_galley = painter.layout_no_wrap(
        undo_text,
        theme::bold_font(theme::TYPE_UI),
        fade_color(ACCENT, fade),
    );

    let pad_x = 14.0;
    let gap = 12.0;
    let btn_pad_x = 8.0;
    let btn_w = undo_galley.size().x + btn_pad_x * 2.0;
    let height = 34.0;
    let total_w = pad_x + text_galley.size().x + gap + btn_w + 6.0;

    let rect = Rect::from_center_size(
        pos2(card.center().x, card.top() + 18.0 + height * 0.5),
        vec2(total_w, height),
    );

    let bg = fade_color(SURFACE, fade * 0.96);
    let border = fade_color(ACCENT, fade * 0.72);
    painter.rect(
        rect,
        CornerRadius::same(99),
        bg,
        Stroke::new(1.0_f32, border),
        StrokeKind::Inside,
    );

    painter.galley(
        pos2(
            rect.left() + pad_x,
            rect.center().y - text_galley.size().y * 0.5,
        ),
        text_galley,
        fade_color(TEXT, fade),
    );

    let btn_rect = Rect::from_center_size(
        pos2(rect.right() - 6.0 - btn_w * 0.5, rect.center().y),
        vec2(btn_w, 24.0),
    );
    let response = ui
        .interact(btn_rect, Id::unique("undo-skip-btn"), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Undo skip"));
    if response.hovered() || response.has_focus() {
        painter.rect_filled(
            btn_rect,
            CornerRadius::same(99),
            fade_color(
                Color32::from_rgba_unmultiplied(ACCENT.r(), ACCENT.g(), ACCENT.b(), 36),
                fade,
            ),
        );
    }
    paint_focus_ring(
        painter,
        btn_rect,
        CornerRadius::same(99),
        response.has_focus(),
    );
    painter.galley(
        btn_rect.center() - undo_galley.size() * 0.5,
        undo_galley,
        fade_color(ACCENT, fade),
    );

    if remaining_secs <= 0.45 {
        ui.ctx().request_repaint_after(Duration::from_millis(50));
    } else {
        ui.ctx()
            .request_repaint_after(Duration::from_secs_f32((remaining_secs - 0.45).max(0.01)));
    }
    response.clicked()
}

pub(crate) fn draw_notice(
    notice: &mut Option<Notice>,
    painter: &egui::Painter,
    card: Rect,
    ctx: &egui::Context,
    top_offset: f32,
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
        NoticeKind::Info => (NOTICE_INFO_BG, BORDER, NOTICE_INFO_FG),
        NoticeKind::Error => (NOTICE_ERROR_BG, NOTICE_ERROR_BORDER, NOTICE_ERROR_FG),
    };

    let font = theme::body_font(theme::TYPE_UI);
    let galley = painter.layout_no_wrap(current.text.clone(), font, fade_color(foreground, fade));
    let size = galley.size() + vec2(24.0, 12.0);
    let rect = Rect::from_center_size(
        pos2(card.center().x, card.top() + top_offset + size.y * 0.5),
        size,
    );

    painter.rect(
        rect,
        CornerRadius::same(10),
        fade_color(background, fade),
        Stroke::new(1.0_f32, fade_color(border, fade)),
        StrokeKind::Inside,
    );
    painter.galley(
        rect.min + vec2(12.0, 6.0),
        galley,
        fade_color(foreground, fade),
    );

    let remaining = current.until - now;
    if remaining <= 0.45 {
        ctx.request_repaint_after(Duration::from_millis(50));
    } else {
        ctx.request_repaint_after(Duration::from_secs_f64((remaining - 0.45).max(0.01)));
    }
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
        Color32::from_rgba_unmultiplied(
            theme::OVERLAY_DARK.r(),
            theme::OVERLAY_DARK.g(),
            theme::OVERLAY_DARK.b(),
            228,
        ),
    );

    let inner = screen.shrink(26.0);
    painter.rect(
        inner,
        CornerRadius::same(24),
        Color32::from_rgba_unmultiplied(ACCENT.r(), ACCENT.g(), ACCENT.b(), 16),
        Stroke::new(2.0_f32, ACCENT),
        StrokeKind::Inside,
    );

    let center = screen.center();
    painter.text(
        center - vec2(0.0, 26.0),
        Align2::CENTER_CENTER,
        "DROP THE EVIDENCE",
        theme::display_font(theme::TYPE_DISPLAY_LG),
        TEXT,
    );
    painter.text(
        center + vec2(0.0, 20.0),
        Align2::CENTER_CENTER,
        "A folder, or a pile of photos and videos. We'll take it from there.",
        theme::body_font(theme::TYPE_BODY),
        MUTED,
    );
    painter.text(
        center + vec2(0.0, 46.0),
        Align2::CENTER_CENTER,
        "JPG · PNG · HEIC · WEBP · MP4 · MOV · WMV · and a few more",
        theme::body_font(theme::TYPE_BADGE),
        MUTED_DIM,
    );
}

/// Shared modal chrome: dimmed click-blocking backdrop, clamped card width,
/// title row with a vector close button, and separator.
fn modal_shell<T>(
    ctx: &egui::Context,
    id: &str,
    title: &str,
    preferred_width: f32,
    mut body: impl FnMut(&mut egui::Ui) -> Option<T>,
) -> (Option<T>, bool) {
    let mut closed = false;
    let screen = ctx.content_rect();
    let width = preferred_width.min((screen.width() - 36.0).max(260.0));

    let backdrop = egui::Area::new(Id::unique(format!("{id}-backdrop-hit")))
        .order(Order::Middle)
        .fixed_pos(screen.min)
        .show(ctx, |ui| {
            ui.allocate_exact_size(screen.size(), Sense::click()).1
        })
        .inner;
    if backdrop.clicked() {
        closed = true;
    }

    let mut result = None;
    egui::Area::new(Id::unique(format!("{id}-modal-card")))
        .order(Order::Foreground)
        .anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0))
        .show(ctx, |ui| {
            egui::Frame::NONE
                .fill(ELEVATED)
                .stroke(Stroke::new(1.0_f32, BORDER))
                .corner_radius(CornerRadius::same(16))
                .inner_margin(egui::Margin::same(22))
                .shadow(egui::Shadow {
                    offset: [0, 14],
                    blur: 36,
                    spread: 0,
                    color: Color32::from_black_alpha(150),
                })
                .show(ui, |ui| {
                    ui.set_width((width - 44.0).max(200.0));
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(title)
                                .font(theme::bold_font(theme::TYPE_TITLE))
                                .color(TEXT),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if close_icon_button(ui).clicked() {
                                closed = true;
                            }
                        });
                    });
                    ui.add_space(6.0);
                    ui.separator();
                    ui.add_space(10.0);
                    result = body(ui);
                });
        });
    (result, closed)
}

pub(crate) fn draw_ffmpeg_dialog(ctx: &egui::Context) -> FfmpegDialogAction {
    let (action, closed) = modal_shell(ctx, "ffmpeg", "Video playback needs FFmpeg", 420.0, |ui| {
        let mut action = None;
        ui.label(
                RichText::new(
                    "Photos already work offline without it. Point Photo Roulette to your ffmpeg binary to unlock MP4, MOV, WMV, and HEIC playback.",
                )
                .font(theme::body_font(theme::TYPE_BODY))
                .color(MUTED),
            );
        ui.add_space(8.0);
        ui.label(
            RichText::new(video::install_hint())
                .font(theme::body_font(theme::TYPE_UI))
                .color(MUTED_DIM),
        );
        ui.add_space(16.0);

        ui.horizontal(|ui| {
            let locate = primary_button(ui, "Locate ffmpeg…", vec2(150.0, 38.0), true);
            if locate.clicked() {
                locate.surrender_focus();
                let picked = rfd::FileDialog::new()
                    .set_title("Choose the ffmpeg executable")
                    .pick_file();
                if let Some(path) = picked {
                    if video::validate_ffmpeg(&path) {
                        action = Some(FfmpegDialogAction::Configured(path));
                    } else {
                        action = Some(FfmpegDialogAction::Invalid);
                    }
                }
            }

            let dl = secondary_button(ui, "Download FFmpeg ↗", vec2(148.0, 38.0));
            if dl.clicked() {
                dl.surrender_focus();
                ctx.open_url(egui::OpenUrl::new_tab("https://ffmpeg.org/download.html"));
            }

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let close_btn = ghost_button(ui, "Not now");
                if close_btn.clicked() {
                    close_btn.surrender_focus();
                    action = Some(FfmpegDialogAction::Close);
                }
            });
        });
        action
    });
    match action {
        Some(action) => action,
        None if closed => FfmpegDialogAction::Close,
        None => FfmpegDialogAction::None,
    }
}

/// Animated slide-over Options drawer anchored to the right edge with dimmed backdrop.
#[allow(clippy::too_many_arguments)]
pub(crate) fn draw_options_drawer(
    ctx: &egui::Context,
    open: bool,
    reset_armed: &mut bool,
    settings: &mut Settings,
    active_roots: &[PathBuf],
    recent_folders: &[PathBuf],
    ffmpeg_available: bool,
    reduced_motion: bool,
    has_current: bool,
    current_is_photo: bool,
    has_round: bool,
) -> OptionsAction {
    let raw_t = if reduced_motion {
        if open { 1.0 } else { 0.0 }
    } else {
        ctx.animate_bool_with_time(Id::unique("options-drawer-open"), open, 0.26)
    };
    if !open && raw_t <= 0.005 {
        *reset_armed = false;
        return OptionsAction::None;
    }

    let t = theme::ease_out_calm(raw_t);
    let mut action = OptionsAction::None;
    let screen = ctx.content_rect();
    let drawer_w = 326.0_f32.min((screen.width() - 36.0).max(260.0));

    // Soft backdrop dim (clickable to dismiss).
    let backdrop_alpha = (115.0 * t).round() as u8;
    let backdrop_painter =
        ctx.layer_painter(LayerId::new(Order::Middle, Id::unique("options-backdrop")));
    backdrop_painter.rect_filled(
        screen,
        CornerRadius::ZERO,
        Color32::from_rgba_unmultiplied(
            theme::OVERLAY_DARK.r(),
            theme::OVERLAY_DARK.g(),
            theme::OVERLAY_DARK.b(),
            backdrop_alpha,
        ),
    );
    if open {
        let backdrop_rect =
            Rect::from_min_max(screen.min, pos2(screen.right() - drawer_w, screen.bottom()));
        let backdrop_resp = egui::Area::new(Id::unique("options-backdrop-hit"))
            .order(Order::Middle)
            .fixed_pos(backdrop_rect.min)
            .show(ctx, |ui| {
                ui.allocate_exact_size(backdrop_rect.size(), Sense::click())
                    .1
            })
            .inner;
        if backdrop_resp.clicked() {
            action = OptionsAction::Close;
        }
    }

    let offset_x = (1.0 - t) * (drawer_w + 18.0);
    let drawer_pos = pos2(screen.right() - drawer_w + offset_x, screen.top());
    let drawer_h = screen.height();

    egui::Area::new(Id::unique("options-drawer"))
        .order(Order::Foreground)
        .fixed_pos(drawer_pos)
        .show(ctx, |ui| {
            egui::Frame::NONE
                .fill(ELEVATED_DEEP)
                .stroke(Stroke::new(1.0_f32, BORDER))
                .inner_margin(egui::Margin::symmetric(20, 18))
                .shadow(egui::Shadow {
                    offset: [-10, 0],
                    blur: 32,
                    spread: 0,
                    color: Color32::from_black_alpha((120.0 * t).round() as u8),
                })
                .show(ui, |ui| {
                    ui.set_width(drawer_w - 40.0);
                    ui.set_height(drawer_h - 36.0);

                    ui.vertical(|ui| {
                        // Header — unified 16px Sentence case matching all modals.
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new("Options")
                                    .font(theme::bold_font(theme::TYPE_TITLE))
                                    .color(TEXT),
                            );
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if close_icon_button(ui).clicked() {
                                        action = OptionsAction::Close;
                                    }
                                },
                            );
                        });
                        ui.add_space(6.0);
                        ui.separator();
                        ui.add_space(10.0);

                        // Footer is laid out bottom-up first so the ScrollArea gets
                        // the exact remaining height on any window size or DPI.
                        ui.with_layout(egui::Layout::bottom_up(egui::Align::LEFT), |ui| {
                            ui.spacing_mut().item_spacing.y = 8.0;
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(format!(
                                        "Photo Roulette v{}",
                                        env!("CARGO_PKG_VERSION")
                                    ))
                                    .font(theme::body_font(theme::TYPE_BADGE))
                                    .color(MUTED_DIM),
                                );
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        let ffmpeg_status = if ffmpeg_available {
                                            "FFmpeg ready"
                                        } else {
                                            "FFmpeg missing"
                                        };
                                        ui.label(
                                            RichText::new(ffmpeg_status)
                                                .font(theme::body_font(theme::TYPE_BADGE))
                                                .color(if ffmpeg_available {
                                                    theme::GOOD
                                                } else {
                                                    DANGER
                                                }),
                                        );
                                    },
                                );
                            });

                            if has_round {
                                let label = if *reset_armed {
                                    "Confirm reset round?"
                                } else {
                                    "Reset round…"
                                };
                                let btn = danger_button(
                                    ui,
                                    label,
                                    *reset_armed,
                                    vec2(ui.available_width(), 34.0),
                                );
                                if btn.clicked() {
                                    btn.surrender_focus();
                                    if *reset_armed {
                                        *reset_armed = false;
                                        action = OptionsAction::ResetRound;
                                    } else {
                                        *reset_armed = true;
                                    }
                                }
                            }

                            ui.horizontal(|ui| {
                                let avail = ui.available_width();
                                let half = ((avail - ui.spacing().item_spacing.x) * 0.5).max(80.0);
                                let ffmpeg_btn =
                                    secondary_button(ui, "Locate ffmpeg…", vec2(half, 34.0));
                                if ffmpeg_btn.clicked() {
                                    ffmpeg_btn.surrender_focus();
                                    action = OptionsAction::OpenFfmpegDialog;
                                }
                                let keys_btn =
                                    secondary_button(ui, "Shortcuts (?)", vec2(half, 34.0));
                                if keys_btn.clicked() {
                                    keys_btn.surrender_focus();
                                    action = OptionsAction::OpenShortcuts;
                                }
                            });

                            ui.separator();

                            let scroll_h = ui.available_height().max(100.0);
                            let scroll_w = ui.available_width();
                            ui.allocate_ui_with_layout(
                                vec2(scroll_w, scroll_h),
                                egui::Layout::top_down(egui::Align::LEFT),
                                |ui| {
                                    egui::ScrollArea::vertical()
                                        .auto_shrink([false, false])
                                        .show(ui, |ui| {
                                            // Media filter
                                            ui.label(
                                                RichText::new("MEDIA FILTER")
                                                    .font(theme::bold_font(theme::TYPE_EYEBROW))
                                                    .color(MUTED_DIM)
                                                    .extra_letter_spacing(1.0),
                                            );
                                            ui.add_space(4.0);
                                            ui.horizontal(|ui| {
                                                for filter in [
                                                    MediaFilter::All,
                                                    MediaFilter::Photos,
                                                    MediaFilter::Videos,
                                                ] {
                                                    let chip = chip_button(
                                                        ui,
                                                        filter.label(),
                                                        settings.media_filter == filter,
                                                    );
                                                    if chip.clicked()
                                                        && settings.media_filter != filter
                                                    {
                                                        chip.surrender_focus();
                                                        settings.media_filter = filter;
                                                        action = OptionsAction::FilterChanged;
                                                    }
                                                }
                                            });

                                            ui.add_space(14.0);
                                            ui.label(
                                                RichText::new("AUTO-DEAL TIMER")
                                                    .font(theme::bold_font(theme::TYPE_EYEBROW))
                                                    .color(MUTED_DIM)
                                                    .extra_letter_spacing(1.0),
                                            );
                                            ui.add_space(4.0);
                                            ui.horizontal(|ui| {
                                                for (label, value) in [
                                                    ("Off", None),
                                                    ("5s", Some(5)),
                                                    ("10s", Some(10)),
                                                    ("15s", Some(15)),
                                                ] {
                                                    let chip = chip_button(
                                                        ui,
                                                        label,
                                                        settings.auto_deal_secs == value,
                                                    );
                                                    if chip.clicked()
                                                        && settings.auto_deal_secs != value
                                                    {
                                                        chip.surrender_focus();
                                                        settings.auto_deal_secs = value;
                                                        action = OptionsAction::SettingsChanged;
                                                    }
                                                }
                                            });

                                            ui.add_space(14.0);
                                            ui.label(
                                                RichText::new("PLAYBACK")
                                                    .font(theme::bold_font(theme::TYPE_EYEBROW))
                                                    .color(MUTED_DIM)
                                                    .extra_letter_spacing(1.0),
                                            );
                                            ui.add_space(4.0);
                                            ui.spacing_mut().item_spacing.y = 6.0;
                                            let mut changed = false;
                                            for (value, label) in [
                                                (
                                                    &mut settings.dramatic_suspense,
                                                    "Dramatic shuffle suspense",
                                                ),
                                                (
                                                    &mut settings.loop_videos,
                                                    "Loop videos automatically",
                                                ),
                                                (
                                                    &mut settings.resume_round,
                                                    "Resume unfinished round on relaunch",
                                                ),
                                                (
                                                    &mut settings.show_subfolder,
                                                    "Show subfolder badge on media",
                                                ),
                                                (&mut settings.ambient_glow, "Ambient edge glow"),
                                                (
                                                    &mut settings.reduce_motion,
                                                    "Reduce motion (skip fades & spinners)",
                                                ),
                                            ] {
                                                if ui
                                                    .checkbox(
                                                        value,
                                                        RichText::new(label)
                                                            .font(theme::body_font(
                                                                theme::TYPE_BODY,
                                                            ))
                                                            .color(TEXT),
                                                    )
                                                    .changed()
                                                {
                                                    changed = true;
                                                }
                                            }
                                            if changed {
                                                action = OptionsAction::SettingsChanged;
                                            }

                                            if has_current {
                                                ui.add_space(14.0);
                                                ui.separator();
                                                ui.add_space(10.0);
                                                ui.label(
                                                    RichText::new("CURRENT ITEM")
                                                        .font(theme::bold_font(theme::TYPE_EYEBROW))
                                                        .color(MUTED_DIM)
                                                        .extra_letter_spacing(1.0),
                                                );
                                                ui.add_space(4.0);
                                                ui.horizontal_wrapped(|ui| {
                                                    let reveal =
                                                        chip_button(ui, "Reveal (E)", false);
                                                    if reveal.clicked() {
                                                        reveal.surrender_focus();
                                                        action = OptionsAction::RevealCurrent;
                                                    }
                                                    if current_is_photo {
                                                        let copy = chip_button(
                                                            ui,
                                                            "Copy photo (C)",
                                                            false,
                                                        );
                                                        if copy.clicked() {
                                                            copy.surrender_focus();
                                                            action = OptionsAction::CopyPhoto;
                                                        }
                                                    }
                                                    let skip = chip_button(
                                                        ui,
                                                        "Skip for session (X)",
                                                        false,
                                                    );
                                                    if skip.clicked() {
                                                        skip.surrender_focus();
                                                        action = OptionsAction::ExcludeCurrent;
                                                    }
                                                });
                                            }

                                            if !recent_folders.is_empty() {
                                                ui.add_space(14.0);
                                                ui.separator();
                                                ui.add_space(10.0);
                                                ui.label(
                                                    RichText::new("RECENT FOLDERS")
                                                        .font(theme::bold_font(theme::TYPE_EYEBROW))
                                                        .color(MUTED_DIM)
                                                        .extra_letter_spacing(1.0),
                                                );
                                                ui.add_space(4.0);
                                                for folder in recent_folders.iter().take(5) {
                                                    let display = folder
                                                        .file_name()
                                                        .and_then(|name| name.to_str())
                                                        .map(|name| {
                                                            theme::truncate_middle(name, 34)
                                                        })
                                                        .unwrap_or_else(|| {
                                                            crate::platform::display_path(folder)
                                                        });
                                                    let resp = row_button(
                                                        ui,
                                                        &display,
                                                        vec2(ui.available_width(), 32.0),
                                                    )
                                                    .on_hover_text(crate::platform::display_path(
                                                        folder,
                                                    ));
                                                    if resp.clicked() {
                                                        resp.surrender_focus();
                                                        action = OptionsAction::OpenFolder(
                                                            folder.clone(),
                                                        );
                                                    }
                                                }
                                            }

                                            let has_file_root = active_roots.iter().any(|path| {
                                                crate::loader::is_image_file(path)
                                                    || crate::loader::is_video_file(path)
                                            });
                                            if active_roots.len() > 1 || has_file_root {
                                                ui.add_space(14.0);
                                                ui.separator();
                                                ui.add_space(10.0);
                                                let unit = if has_file_root {
                                                    "SOURCES"
                                                } else {
                                                    "FOLDERS"
                                                };
                                                ui.label(
                                                    RichText::new(format!(
                                                        "ACTIVE MIX ({} {unit})",
                                                        active_roots.len()
                                                    ))
                                                    .font(theme::bold_font(theme::TYPE_EYEBROW))
                                                    .color(MUTED_DIM)
                                                    .extra_letter_spacing(1.0),
                                                );
                                                ui.add_space(4.0);
                                                for folder in active_roots {
                                                    let display = folder
                                                        .file_name()
                                                        .and_then(|name| name.to_str())
                                                        .map(|name| {
                                                            theme::truncate_middle(name, 26)
                                                        })
                                                        .unwrap_or_else(|| {
                                                            crate::platform::display_path(folder)
                                                        });
                                                    ui.horizontal(|ui| {
                                                        ui.label(
                                                            RichText::new(display)
                                                                .font(theme::body_font(
                                                                    theme::TYPE_UI,
                                                                ))
                                                                .color(TEXT),
                                                        )
                                                        .on_hover_text(
                                                            crate::platform::display_path(folder),
                                                        );
                                                        ui.with_layout(
                                                            egui::Layout::right_to_left(
                                                                egui::Align::Center,
                                                            ),
                                                            |ui| {
                                                                let remove = close_icon_button(ui)
                                                                    .on_hover_text(
                                                                        "Remove from mix",
                                                                    );
                                                                if remove.clicked() {
                                                                    remove.surrender_focus();
                                                                    action =
                                                                        OptionsAction::RemoveFolder(
                                                                            folder.clone(),
                                                                        );
                                                                }
                                                            },
                                                        );
                                                    });
                                                }
                                            }

                                            ui.add_space(12.0);
                                            if !active_roots.is_empty() {
                                                let rescan = secondary_button(
                                                    ui,
                                                    "Rescan folder",
                                                    vec2(ui.available_width(), 34.0),
                                                );
                                                if rescan.clicked() {
                                                    rescan.surrender_focus();
                                                    action = OptionsAction::RescanFolder;
                                                }
                                                ui.add_space(6.0);
                                            }
                                            let add_btn = secondary_button(
                                                ui,
                                                "+ Add folder to mix…",
                                                vec2(ui.available_width(), 34.0),
                                            );
                                            if add_btn.clicked() {
                                                add_btn.surrender_focus();
                                                action = OptionsAction::AddFolder;
                                            }
                                        });
                                },
                            );
                        });
                    });
                });
        });

    action
}

/// Clean keyboard & mouse shortcut reference modal opened via `?` or Options.
/// Returns `true` if the user closed it.
pub(crate) fn draw_shortcuts_dialog(ctx: &egui::Context) -> bool {
    let (_, closed) = modal_shell(
        ctx,
        "shortcuts",
        "Keyboard & mouse shortcuts",
        430.0,
        |ui| {
            let rows = [
                ("Space / →", "Deal next (or step forward after going back)"),
                ("Backspace", "Previous item"),
                ("← / → (photos)", "Previous / next item"),
                ("← / → (video)", "Seek −5s / +5s"),
                ("P / Click video", "Pause or play video / animated GIF"),
                ("R", "Restart current video"),
                ("M", "Mute / unmute audio"),
                ("F / Double-click", "Toggle full screen (auto-hides chrome)"),
                ("E", "Reveal current file in folder"),
                ("C", "Copy current photo to clipboard"),
                ("X", "Skip current item for this session"),
                ("Z", "Undo last skip (10s window)"),
                ("Ctrl/Cmd + O", "Open folder picker"),
                ("?", "Open / close this cheat-sheet"),
                ("Esc", "Close active drawer/dialog, or exit fullscreen"),
            ];
            let max_grid_height = (ctx.content_rect().height() - 250.0).max(150.0);
            egui::ScrollArea::vertical()
                .max_height(max_grid_height)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    egui::Grid::new("shortcuts-grid")
                        .num_columns(2)
                        .spacing([18.0, 6.0])
                        .show(ui, |ui| {
                            for (keys, desc) in rows {
                                egui::Frame::NONE
                                    .fill(SURFACE)
                                    .stroke(Stroke::new(1.0_f32, BORDER))
                                    .corner_radius(CornerRadius::same(6))
                                    .inner_margin(egui::Margin::symmetric(8, 3))
                                    .show(ui, |ui| {
                                        ui.label(
                                            RichText::new(keys)
                                                .font(theme::bold_font(theme::TYPE_BADGE))
                                                .color(ACCENT),
                                        );
                                    });
                                ui.label(
                                    RichText::new(desc)
                                        .font(theme::body_font(theme::TYPE_UI))
                                        .color(MUTED),
                                );
                                ui.end_row();
                            }
                        });
                });

            ui.add_space(14.0);
            let mut got_it = None;
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let done = primary_button(ui, "Got it", vec2(96.0, 34.0), true);
                if done.clicked() {
                    done.surrender_focus();
                    got_it = Some(());
                }
            });
            got_it
        },
    );
    closed
}
