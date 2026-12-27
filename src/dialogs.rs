//! Overlays, toast notices, undo-skip chip, FFmpeg setup dialog, and slide-over Options drawer.

use std::path::PathBuf;
use std::time::Duration;

use eframe::egui::{
    self, Align2, Color32, CornerRadius, Id, LayerId, Order, Rect, RichText, Sense, Stroke,
    StrokeKind, pos2, vec2,
};

use crate::settings::{MediaFilter, Settings};
use crate::theme::{self, ACCENT, BORDER, CARD, DANGER, MUTED, MUTED_DIM, SURFACE, TEXT};
use crate::video;
use crate::widgets::{
    chip_button, danger_button, fade_color, ghost_button, primary_button, secondary_button,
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
        fade_color(Color32::from_rgb(240, 237, 232), fade),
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
    if response.hovered() {
        painter.rect_filled(
            btn_rect,
            CornerRadius::same(99),
            fade_color(
                Color32::from_rgba_unmultiplied(ACCENT.r(), ACCENT.g(), ACCENT.b(), 36),
                fade,
            ),
        );
    }
    painter.galley(
        btn_rect.center() - undo_galley.size() * 0.5,
        undo_galley,
        fade_color(ACCENT, fade),
    );

    ui.ctx().request_repaint_after(Duration::from_millis(50));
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

    ctx.request_repaint();
}

pub(crate) fn draw_ffmpeg_dialog(ctx: &egui::Context) -> FfmpegDialogAction {
    let mut action = FfmpegDialogAction::None;
    let screen = ctx.content_rect();
    let backdrop_painter =
        ctx.layer_painter(LayerId::new(Order::Middle, Id::unique("ffmpeg-backdrop")));
    backdrop_painter.rect_filled(
        screen,
        CornerRadius::ZERO,
        Color32::from_rgba_unmultiplied(4, 4, 8, 178),
    );

    egui::Area::new(Id::unique("ffmpeg-modal-card"))
        .order(Order::Foreground)
        .anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0))
        .show(ctx, |ui| {
            egui::Frame::NONE
                .fill(Color32::from_rgb(20, 20, 28))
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
                    ui.set_width(420.0);
                    ui.label(
                        RichText::new("Video playback needs FFmpeg")
                            .font(theme::bold_font(theme::TYPE_TITLE))
                            .color(TEXT),
                    );
                    ui.add_space(6.0);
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
                                    action = FfmpegDialogAction::Configured(path);
                                } else {
                                    action = FfmpegDialogAction::Invalid;
                                }
                            }
                        }

                        let dl = secondary_button(ui, "Download FFmpeg ↗", vec2(148.0, 38.0));
                        if dl.clicked() {
                            dl.surrender_focus();
                            ctx.open_url(egui::OpenUrl::new_tab(
                                "https://ffmpeg.org/download.html",
                            ));
                        }

                        ui.with_layout(
                            egui::Layout::right_to_left(egui::Align::Center),
                            |ui| {
                                let close_btn = ghost_button(ui, "Not now");
                                if close_btn.clicked() {
                                    close_btn.surrender_focus();
                                    action = FfmpegDialogAction::Close;
                                }
                            },
                        );
                    });
                });
        });

    action
}

/// Animated slide-over Options drawer anchored to the right edge with dimmed backdrop.
#[allow(clippy::too_many_arguments)]
pub(crate) fn draw_options_drawer(
    ctx: &egui::Context,
    open: bool,
    reset_armed: &mut bool,
    settings: &mut Settings,
    active_roots: &[PathBuf],
    has_current: bool,
    current_is_photo: bool,
    has_round: bool,
) -> OptionsAction {
    let raw_t = ctx.animate_bool_with_time(Id::unique("options-drawer-open"), open, 0.26);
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
        Color32::from_rgba_unmultiplied(4, 4, 8, backdrop_alpha),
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
                .fill(Color32::from_rgb(19, 19, 26))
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
                                    let close = ghost_button(ui, "✕");
                                    if close.clicked() {
                                        close.surrender_focus();
                                        action = OptionsAction::Close;
                                    }
                                },
                            );
                        });
                        ui.add_space(6.0);
                        ui.separator();
                        ui.add_space(10.0);

                        // Dynamic remaining height so the divider sits flush above the pinned footer on any window height.
                        let footer_h = if has_round { 126.0 } else { 84.0 };
                        egui::ScrollArea::vertical()
                            .auto_shrink([false, false])
                            .max_height((ui.available_height() - footer_h).max(120.0))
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
                                    for filter in
                                        [MediaFilter::All, MediaFilter::Photos, MediaFilter::Videos]
                                    {
                                        if chip_button(
                                            ui,
                                            filter.label(),
                                            settings.media_filter == filter,
                                        )
                                        .clicked()
                                            && settings.media_filter != filter
                                        {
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
                                        if chip_button(ui, label, settings.auto_deal_secs == value)
                                            .clicked()
                                            && settings.auto_deal_secs != value
                                        {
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
                                if ui
                                    .checkbox(
                                        &mut settings.show_subfolder,
                                        RichText::new("Show subfolder badge on media")
                                            .font(theme::body_font(12.5))
                                            .color(TEXT),
                                    )
                                    .changed()
                                {
                                    action = OptionsAction::SettingsChanged;
                                }
                                if ui
                                    .checkbox(
                                        &mut settings.ambient_glow,
                                        RichText::new("Ambient edge glow")
                                            .font(theme::body_font(12.5))
                                            .color(TEXT),
                                    )
                                    .changed()
                                {
                                    action = OptionsAction::SettingsChanged;
                                }

                                if has_current {
                                    ui.add_space(14.0);
                                    ui.separator();
                                    ui.add_space(10.0);
                                    ui.label(
                                        RichText::new("CURRENT ITEM")
                                            .font(theme::bold_font(10.5))
                                            .color(MUTED_DIM)
                                            .extra_letter_spacing(1.0),
                                    );
                                    ui.add_space(4.0);
                                    ui.horizontal_wrapped(|ui| {
                                        if chip_button(ui, "Reveal (E)", false).clicked() {
                                            action = OptionsAction::RevealCurrent;
                                        }
                                        if current_is_photo
                                            && chip_button(ui, "Copy photo (C)", false).clicked()
                                        {
                                            action = OptionsAction::CopyPhoto;
                                        }
                                        if chip_button(ui, "Skip for session (X)", false).clicked()
                                        {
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
                                    ui.add_space(14.0);
                                    ui.separator();
                                    ui.add_space(10.0);
                                    ui.label(
                                        RichText::new("RECENT FOLDERS")
                                            .font(theme::bold_font(10.5))
                                            .color(MUTED_DIM)
                                            .extra_letter_spacing(1.0),
                                    );
                                    ui.add_space(4.0);
                                    for folder in existing_recent.iter().take(5) {
                                        let display = folder
                                            .file_name()
                                            .and_then(|name| name.to_str())
                                            .map(|name| theme::truncate_middle(name, 34))
                                            .unwrap_or_else(|| folder.display().to_string());
                                        let resp = ui
                                            .add(
                                                egui::Button::new(
                                                    RichText::new(display)
                                                        .font(theme::body_font(12.5))
                                                        .color(TEXT),
                                                )
                                                .fill(CARD)
                                                .stroke(Stroke::new(1.0_f32, BORDER))
                                                .corner_radius(CornerRadius::same(8))
                                                .min_size(vec2(ui.available_width(), 32.0)),
                                            )
                                            .on_hover_text(folder.display().to_string());
                                        if resp.clicked() {
                                            action = OptionsAction::OpenFolder(folder.clone());
                                        }
                                    }
                                }

                                if active_roots.len() > 1 {
                                    ui.add_space(14.0);
                                    ui.separator();
                                    ui.add_space(10.0);
                                    ui.label(
                                        RichText::new(format!(
                                            "ACTIVE MIX ({} FOLDERS)",
                                            active_roots.len()
                                        ))
                                        .font(theme::bold_font(10.5))
                                        .color(MUTED_DIM)
                                        .extra_letter_spacing(1.0),
                                    );
                                    ui.add_space(4.0);
                                    for folder in active_roots {
                                        let display = folder
                                            .file_name()
                                            .and_then(|name| name.to_str())
                                            .map(|name| theme::truncate_middle(name, 26))
                                            .unwrap_or_else(|| folder.display().to_string());
                                        ui.horizontal(|ui| {
                                            ui.label(
                                                RichText::new(display)
                                                    .font(theme::body_font(12.0))
                                                    .color(TEXT),
                                            )
                                            .on_hover_text(folder.display().to_string());
                                            ui.with_layout(
                                                egui::Layout::right_to_left(egui::Align::Center),
                                                |ui| {
                                                    if ghost_button(ui, "✕")
                                                        .on_hover_text("Remove folder from mix")
                                                        .clicked()
                                                    {
                                                        action = OptionsAction::RemoveFolder(
                                                            folder.clone(),
                                                        );
                                                    }
                                                },
                                            );
                                        });
                                    }
                                }

                                ui.add_space(12.0);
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

                        // Pinned footer
                        ui.with_layout(egui::Layout::bottom_up(egui::Align::LEFT), |ui| {
                            ui.spacing_mut().item_spacing.y = 8.0;
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(format!(
                                        "Photo Roulette v{}",
                                        env!("CARGO_PKG_VERSION")
                                    ))
                                    .font(theme::body_font(11.0))
                                    .color(MUTED_DIM),
                                );
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        let ffmpeg_status = if video::is_available() {
                                            "FFmpeg ready"
                                        } else {
                                            "FFmpeg missing"
                                        };
                                        ui.label(
                                            RichText::new(ffmpeg_status)
                                                .font(theme::body_font(11.0))
                                                .color(if video::is_available() {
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
                        });
                    });
                });
        });

    action
}

/// Clean keyboard & mouse shortcut reference modal opened via `?` or Options.
/// Returns `true` if the user closed it.
pub(crate) fn draw_shortcuts_dialog(ctx: &egui::Context) -> bool {
    let mut close = false;
    let screen = ctx.content_rect();
    let backdrop_painter = ctx.layer_painter(LayerId::new(
        Order::Middle,
        Id::unique("shortcuts-backdrop"),
    ));
    backdrop_painter.rect_filled(
        screen,
        CornerRadius::ZERO,
        Color32::from_rgba_unmultiplied(4, 4, 8, 178),
    );
    let bg_hit = egui::Area::new(Id::unique("shortcuts-backdrop-hit"))
        .order(Order::Middle)
        .fixed_pos(screen.min)
        .show(ctx, |ui| {
            ui.allocate_exact_size(screen.size(), Sense::click()).1
        })
        .inner;
    if bg_hit.clicked() {
        close = true;
    }

    egui::Area::new(Id::unique("shortcuts-modal-card"))
        .order(Order::Foreground)
        .anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0))
        .show(ctx, |ui| {
            egui::Frame::NONE
                .fill(Color32::from_rgb(20, 20, 28))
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
                    ui.set_width(430.0);
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new("Keyboard & mouse shortcuts")
                                .font(theme::bold_font(theme::TYPE_TITLE))
                                .color(TEXT),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ghost_button(ui, "✕").clicked() {
                                close = true;
                            }
                        });
                    });
                    ui.add_space(6.0);
                    ui.separator();
                    ui.add_space(10.0);

                    let rows = [
                        ("Space / →", "Deal next (or step forward on photos)"),
                        ("Backspace / ←", "Previous item (or seek −5s on video)"),
                        ("→ (on video)", "Seek forward +5s"),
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
                        ("Esc", "Close active drawer or dialog"),
                    ];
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
                                                .font(theme::bold_font(11.0))
                                                .color(ACCENT),
                                        );
                                    });
                                ui.label(
                                    RichText::new(desc)
                                        .font(theme::body_font(12.0))
                                        .color(MUTED),
                                );
                                ui.end_row();
                            }
                        });

                    ui.add_space(14.0);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let done = primary_button(ui, "Got it", vec2(96.0, 34.0), true);
                        if done.clicked() {
                            done.surrender_focus();
                            close = true;
                        }
                    });
                });
        });

    close
}
