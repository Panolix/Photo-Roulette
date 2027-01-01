use std::path::Path;

use eframe::egui::{
    self, Align2, Color32, CornerRadius, Rect, RichText, Sense, Stroke, StrokeKind, Vec2, pos2,
    vec2,
};

use crate::deck::Round;
use crate::theme::{
    self, ACCENT, ACCENT_HOVER, ACCENT_PRESSED, BORDER, CARD, CARD_BACK, DANGER, ELEVATED, GOOD,
    INK, MUTED, MUTED_DIM, PANEL_HOVER, SURFACE, SURFACE_ACTIVE, SURFACE_HOVER, SURFACE_PRESSED,
    TEXT,
};

const TAU: f32 = std::f32::consts::TAU;

#[derive(Clone, Copy)]
pub(crate) enum IconKind {
    Close,
    Fullscreen(bool),
    Checkbox(bool),
}

/// Shared visible focus ring for custom-painted controls.
pub(crate) fn paint_focus_ring(
    painter: &egui::Painter,
    rect: Rect,
    radius: CornerRadius,
    focused: bool,
) {
    if focused {
        painter.rect_stroke(
            rect.expand(2.0),
            radius,
            Stroke::new(2.0_f32, ACCENT),
            StrokeKind::Outside,
        );
    }
}

fn paint_icon(
    painter: &egui::Painter,
    kind: IconKind,
    center: egui::Pos2,
    size: f32,
    color: Color32,
) {
    match kind {
        IconKind::Close => theme::draw_close_icon(painter, center, size, color),
        IconKind::Fullscreen(exit) => {
            theme::draw_fullscreen_icon(painter, center, size, exit, color)
        }
        IconKind::Checkbox(checked) => {
            theme::draw_checkbox_icon(painter, center, size, checked, color)
        }
    }
}

/// Custom-painted ghost icon (optionally with a text label) used in toolbars
/// and modal chrome so icons stay crisp and accessible without font fallback.
pub(crate) fn icon_ghost_button(
    ui: &mut egui::Ui,
    kind: IconKind,
    label: Option<&str>,
    active: bool,
    accessible_label: &str,
    size: Vec2,
) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    let hovered = response.hovered();
    let painter = ui.painter();
    if hovered || active {
        let fill = if active {
            Color32::from_rgba_unmultiplied(ACCENT.r(), ACCENT.g(), ACCENT.b(), 26)
        } else {
            PANEL_HOVER
        };
        painter.rect_filled(rect, CornerRadius::same(7), fill);
    }
    paint_focus_ring(painter, rect, CornerRadius::same(7), response.has_focus());
    let color = if active {
        ACCENT
    } else if hovered {
        TEXT
    } else {
        MUTED
    };
    let icon_size = 14.0;
    if let Some(text) = label {
        let galley =
            painter.layout_no_wrap(text.to_owned(), theme::bold_font(theme::TYPE_UI), color);
        let gap = 6.0;
        let total_w = icon_size + gap + galley.size().x;
        let start_x = rect.center().x - total_w * 0.5;
        paint_icon(
            painter,
            kind,
            pos2(start_x + icon_size * 0.5, rect.center().y),
            icon_size,
            color,
        );
        painter.galley(
            pos2(
                start_x + icon_size + gap,
                rect.center().y - galley.size().y * 0.5,
            ),
            galley,
            color,
        );
    } else {
        paint_icon(painter, kind, rect.center(), 16.0, color);
    }
    let role = match kind {
        IconKind::Checkbox(checked) => {
            response.widget_info(|| {
                egui::WidgetInfo::selected(egui::Role::CheckBox, true, checked, accessible_label)
            });
            return response;
        }
        _ => egui::Role::Button,
    };
    response.widget_info(|| egui::WidgetInfo::labeled(role, true, accessible_label));
    response
}

pub(crate) fn close_icon_button(ui: &mut egui::Ui) -> egui::Response {
    icon_ghost_button(ui, IconKind::Close, None, false, "Close", vec2(28.0, 28.0))
        .on_hover_text("Close (Esc)")
}

/// Primary coral pill CTA with smooth hover/press feedback, soft ambient glow,
/// subtle press scale, optional keycap badge, and outer focus ring.
/// Replaces the old abrupt 1px white top-bar highlight line.
pub(crate) fn primary_button(
    ui: &mut egui::Ui,
    label: &str,
    size: Vec2,
    enabled: bool,
) -> egui::Response {
    primary_button_with_hint(ui, label, None, size, enabled)
}

pub(crate) fn primary_button_with_hint(
    ui: &mut egui::Ui,
    label: &str,
    key_hint: Option<&str>,
    size: Vec2,
    enabled: bool,
) -> egui::Response {
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(size, sense);
    let response = if enabled {
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        response
    };

    let ctx = ui.ctx();
    let hover_t = theme::ease_out_calm(ctx.animate_bool_with_time(
        response.id.with("hover"),
        enabled && response.hovered(),
        0.20,
    ));
    let press_t = theme::ease_out_calm(ctx.animate_bool_with_time(
        response.id.with("press"),
        enabled && response.is_pointer_button_down_on(),
        0.11,
    ));

    let painter = ui.painter();
    let radius = CornerRadius::same(14);
    let scale = 1.0 - 0.014 * press_t;
    let draw_rect = Rect::from_center_size(rect.center(), rect.size() * scale);

    if enabled {
        // Calm, steady ambient shadow beneath the pill — no flashy hover flare.
        let glow_alpha = (26.0 + 8.0 * hover_t - 6.0 * press_t).clamp(0.0, 255.0) as u8;
        let glow_rect = draw_rect.expand2(vec2(1.5, 2.5)).translate(vec2(0.0, 2.5));
        painter.rect_filled(
            glow_rect,
            CornerRadius::same(16),
            Color32::from_rgba_unmultiplied(ACCENT.r(), ACCENT.g(), ACCENT.b(), glow_alpha),
        );
    }

    let bg = if !enabled {
        CARD_BACK
    } else {
        let hovered_mix = theme::lerp_color(ACCENT, ACCENT_HOVER, hover_t);
        theme::lerp_color(hovered_mix, ACCENT_PRESSED, press_t)
    };
    let fg = if enabled { INK } else { MUTED };
    let border = if enabled {
        Stroke::new(1.0_f32, Color32::from_white_alpha(28))
    } else {
        Stroke::new(1.0_f32, BORDER)
    };

    painter.rect(draw_rect, radius, bg, border, StrokeKind::Inside);

    if enabled {
        paint_focus_ring(
            painter,
            draw_rect,
            CornerRadius::same(17),
            response.has_focus(),
        );
    }

    let text_galley =
        painter.layout_no_wrap(label.to_owned(), theme::bold_font(theme::TYPE_CTA), fg);
    if let Some(hint) = key_hint.filter(|_| enabled && rect.width() >= 220.0) {
        let hint_galley =
            painter.layout_no_wrap(hint.to_owned(), theme::bold_font(theme::TYPE_BADGE), fg);
        let badge_pad = vec2(8.0, 3.0);
        let badge_size = hint_galley.size() + badge_pad * 2.0;
        let gap = 10.0;
        let total_w = text_galley.size().x + gap + badge_size.x;
        let start_x = draw_rect.center().x - total_w * 0.5;
        let text_pos = pos2(start_x, draw_rect.center().y - text_galley.size().y * 0.5);
        painter.galley(text_pos, text_galley, fg);

        let badge_rect = Rect::from_min_size(
            pos2(
                start_x + total_w - badge_size.x,
                draw_rect.center().y - badge_size.y * 0.5,
            ),
            badge_size,
        );
        painter.rect(
            badge_rect,
            CornerRadius::same(6),
            Color32::from_rgba_unmultiplied(INK.r(), INK.g(), INK.b(), 36),
            Stroke::new(
                1.0_f32,
                Color32::from_rgba_unmultiplied(INK.r(), INK.g(), INK.b(), 58),
            ),
            StrokeKind::Inside,
        );
        painter.galley(badge_rect.min + badge_pad, hint_galley, fg);
    } else {
        let text_pos = draw_rect.center() - text_galley.size() * 0.5;
        painter.galley(text_pos, text_galley, fg);
    }

    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, label));
    response
}

pub(crate) fn secondary_button(ui: &mut egui::Ui, label: &str, size: Vec2) -> egui::Response {
    secondary_button_sized(ui, label, size, theme::TYPE_UI, CornerRadius::same(10))
}

pub(crate) fn secondary_button_sized(
    ui: &mut egui::Ui,
    label: &str,
    size: Vec2,
    font_size: f32,
    radius: CornerRadius,
) -> egui::Response {
    ui.scope(|ui| {
        let widgets = &mut ui.style_mut().visuals.widgets;

        widgets.noninteractive.weak_bg_fill = ELEVATED;
        widgets.noninteractive.bg_fill = ELEVATED;
        widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, BORDER);
        widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, MUTED_DIM);
        widgets.noninteractive.corner_radius = radius;

        widgets.inactive.weak_bg_fill = SURFACE;
        widgets.inactive.bg_fill = SURFACE;
        widgets.inactive.bg_stroke = Stroke::new(1.0_f32, BORDER);
        widgets.inactive.fg_stroke = Stroke::new(1.0_f32, TEXT);
        widgets.inactive.corner_radius = radius;
        widgets.inactive.expansion = 0.0;

        widgets.hovered.weak_bg_fill = SURFACE_HOVER;
        widgets.hovered.bg_fill = SURFACE_HOVER;
        widgets.hovered.bg_stroke = Stroke::new(1.0_f32, ACCENT);
        widgets.hovered.fg_stroke = Stroke::new(1.0_f32, TEXT);
        widgets.hovered.corner_radius = radius;
        widgets.hovered.expansion = 0.0;

        widgets.active.weak_bg_fill = SURFACE_ACTIVE;
        widgets.active.bg_fill = SURFACE_ACTIVE;
        widgets.active.bg_stroke = Stroke::new(1.0_f32, ACCENT);
        widgets.active.fg_stroke = Stroke::new(1.0_f32, TEXT);
        widgets.active.corner_radius = radius;
        widgets.active.expansion = 0.0;

        let response = ui.add(
            egui::Button::new(RichText::new(label).font(theme::bold_font(font_size)))
                .min_size(size),
        );
        paint_focus_ring(ui.painter(), response.rect, radius, response.has_focus());
        response
    })
    .inner
}

/// Elevated Options pill button with a crisp sculpted gear icon.
pub(crate) fn options_pill_button(ui: &mut egui::Ui, active: bool) -> egui::Response {
    let size = vec2(98.0, 34.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    let hovered = response.hovered();
    let down = response.is_pointer_button_down_on();

    let bg = if active {
        Color32::from_rgba_unmultiplied(ACCENT.r(), ACCENT.g(), ACCENT.b(), 34)
    } else if down {
        SURFACE_ACTIVE
    } else if hovered {
        PANEL_HOVER
    } else {
        SURFACE
    };
    let border_color = if active || hovered { ACCENT } else { BORDER };
    let fg = if active || hovered {
        TEXT
    } else {
        theme::TEXT_SOFT_DIM
    };

    let painter = ui.painter();
    painter.rect(
        rect,
        CornerRadius::same(9),
        bg,
        Stroke::new(1.0_f32, border_color),
        StrokeKind::Inside,
    );
    paint_focus_ring(painter, rect, CornerRadius::same(9), response.has_focus());

    let galley = painter.layout_no_wrap("Options".to_owned(), theme::bold_font(theme::TYPE_UI), fg);
    let icon_size = 14.0;
    let gap = 7.0;
    let total_w = icon_size + gap + galley.size().x;
    let start_x = rect.center().x - total_w * 0.5;
    let icon_center = pos2(start_x + icon_size * 0.5, rect.center().y);
    theme::draw_gear_icon(
        painter,
        icon_center,
        icon_size,
        if active { ACCENT } else { fg },
    );
    painter.galley(
        pos2(
            start_x + icon_size + gap,
            rect.center().y - galley.size().y * 0.5,
        ),
        galley,
        fg,
    );

    response
        .widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, active, "Options"));
    response
}

/// Subtle ghost control with soft pill hover fill (replaces tiny unframed uppercase text links).
pub(crate) fn ghost_button(ui: &mut egui::Ui, label: &str) -> egui::Response {
    ui.scope(|ui| {
        ui.spacing_mut().button_padding = vec2(9.0, 4.0);
        let widgets = &mut ui.style_mut().visuals.widgets;

        widgets.inactive.weak_bg_fill = Color32::TRANSPARENT;
        widgets.inactive.bg_fill = Color32::TRANSPARENT;
        widgets.inactive.bg_stroke = Stroke::NONE;
        widgets.inactive.fg_stroke = Stroke::new(1.0_f32, MUTED);
        widgets.inactive.corner_radius = CornerRadius::same(7);
        widgets.inactive.expansion = 0.0;

        widgets.hovered.weak_bg_fill = PANEL_HOVER;
        widgets.hovered.bg_fill = PANEL_HOVER;
        widgets.hovered.bg_stroke = Stroke::NONE;
        widgets.hovered.fg_stroke = Stroke::new(1.0_f32, TEXT);
        widgets.hovered.corner_radius = CornerRadius::same(7);
        widgets.hovered.expansion = 0.0;

        widgets.active.weak_bg_fill = SURFACE_PRESSED;
        widgets.active.bg_fill = SURFACE_PRESSED;
        widgets.active.bg_stroke = Stroke::NONE;
        widgets.active.fg_stroke = Stroke::new(1.0_f32, ACCENT);
        widgets.active.corner_radius = CornerRadius::same(7);
        widgets.active.expansion = 0.0;

        let response = ui.add(
            egui::Button::new(RichText::new(label).font(theme::bold_font(theme::TYPE_UI)))
                .min_size(vec2(0.0, 28.0)),
        );
        paint_focus_ring(
            ui.painter(),
            response.rect,
            CornerRadius::same(7),
            response.has_focus(),
        );
        response
    })
    .inner
}

/// Two-step confirmation button for destructive actions like Reset Round.
pub(crate) fn danger_button(
    ui: &mut egui::Ui,
    label: &str,
    armed: bool,
    size: Vec2,
) -> egui::Response {
    let fill = if armed {
        Color32::from_rgba_unmultiplied(DANGER.r(), DANGER.g(), DANGER.b(), 46)
    } else {
        Color32::TRANSPARENT
    };
    let border_color = if armed { DANGER } else { BORDER };
    let text_color = if armed { DANGER } else { MUTED };

    ui.scope(|ui| {
        let widgets = &mut ui.style_mut().visuals.widgets;
        widgets.inactive.weak_bg_fill = fill;
        widgets.inactive.bg_fill = fill;
        widgets.inactive.bg_stroke = Stroke::new(1.0_f32, border_color);
        widgets.inactive.fg_stroke = Stroke::new(1.0_f32, text_color);
        widgets.inactive.corner_radius = CornerRadius::same(8);

        widgets.hovered.weak_bg_fill =
            Color32::from_rgba_unmultiplied(DANGER.r(), DANGER.g(), DANGER.b(), 60);
        widgets.hovered.bg_fill = widgets.hovered.weak_bg_fill;
        widgets.hovered.bg_stroke = Stroke::new(1.0_f32, DANGER);
        widgets.hovered.fg_stroke = Stroke::new(1.0_f32, if armed { TEXT } else { DANGER });
        widgets.hovered.corner_radius = CornerRadius::same(8);

        widgets.active.weak_bg_fill =
            Color32::from_rgba_unmultiplied(DANGER.r(), DANGER.g(), DANGER.b(), 80);
        widgets.active.bg_fill = widgets.active.weak_bg_fill;
        widgets.active.bg_stroke = Stroke::new(1.0_f32, DANGER);
        widgets.active.fg_stroke = Stroke::new(1.0_f32, TEXT);
        widgets.active.corner_radius = CornerRadius::same(8);

        ui.add(
            egui::Button::new(RichText::new(label).font(theme::bold_font(theme::TYPE_UI)))
                .min_size(size),
        )
    })
    .inner
}

pub(crate) fn chip_button(ui: &mut egui::Ui, label: &str, selected: bool) -> egui::Response {
    chip_button_with_radius(ui, label, selected, CornerRadius::same(8))
}

pub(crate) fn recent_chip_button(ui: &mut egui::Ui, label: &str) -> egui::Response {
    chip_button_with_radius(ui, label, false, CornerRadius::same(99))
}

fn chip_button_with_radius(
    ui: &mut egui::Ui,
    label: &str,
    selected: bool,
    radius: CornerRadius,
) -> egui::Response {
    let fill = if selected {
        Color32::from_rgba_unmultiplied(ACCENT.r(), ACCENT.g(), ACCENT.b(), 36)
    } else {
        SURFACE
    };
    let stroke_color = if selected { ACCENT } else { BORDER };
    let text_color = if selected { TEXT } else { MUTED };

    ui.scope(|ui| {
        let widgets = &mut ui.style_mut().visuals.widgets;
        widgets.inactive.weak_bg_fill = fill;
        widgets.inactive.bg_fill = fill;
        widgets.inactive.bg_stroke = Stroke::new(1.0_f32, stroke_color);
        widgets.inactive.fg_stroke = Stroke::new(1.0_f32, text_color);
        widgets.inactive.corner_radius = radius;
        widgets.inactive.expansion = 0.0;

        widgets.hovered.weak_bg_fill = if selected {
            Color32::from_rgba_unmultiplied(ACCENT.r(), ACCENT.g(), ACCENT.b(), 52)
        } else {
            SURFACE_HOVER
        };
        widgets.hovered.bg_fill = widgets.hovered.weak_bg_fill;
        widgets.hovered.bg_stroke = Stroke::new(1.0_f32, ACCENT);
        widgets.hovered.fg_stroke = Stroke::new(1.0_f32, TEXT);
        widgets.hovered.corner_radius = radius;
        widgets.hovered.expansion = 0.0;

        widgets.active.weak_bg_fill = if selected {
            Color32::from_rgba_unmultiplied(ACCENT.r(), ACCENT.g(), ACCENT.b(), 66)
        } else {
            SURFACE_ACTIVE
        };
        widgets.active.bg_fill = widgets.active.weak_bg_fill;
        widgets.active.bg_stroke = Stroke::new(1.0_f32, ACCENT);
        widgets.active.fg_stroke = Stroke::new(1.0_f32, TEXT);
        widgets.active.corner_radius = radius;
        widgets.active.expansion = 0.0;

        let response = ui.add(
            egui::Button::new(RichText::new(label).font(theme::bold_font(theme::TYPE_BADGE)))
                .min_size(vec2(0.0, 30.0)),
        );
        paint_focus_ring(ui.painter(), response.rect, radius, response.has_focus());
        response
    })
    .inner
}

/// Full-width list row with real hover/pressed surface feedback.
pub(crate) fn row_button(ui: &mut egui::Ui, label: &str, size: Vec2) -> egui::Response {
    ui.scope(|ui| {
        let radius = CornerRadius::same(8);
        let widgets = &mut ui.style_mut().visuals.widgets;
        widgets.inactive.weak_bg_fill = CARD;
        widgets.inactive.bg_fill = CARD;
        widgets.inactive.bg_stroke = Stroke::new(1.0_f32, BORDER);
        widgets.inactive.fg_stroke = Stroke::new(1.0_f32, TEXT);
        widgets.inactive.corner_radius = radius;
        widgets.inactive.expansion = 0.0;

        widgets.hovered.weak_bg_fill = SURFACE_HOVER;
        widgets.hovered.bg_fill = SURFACE_HOVER;
        widgets.hovered.bg_stroke = Stroke::new(1.0_f32, ACCENT);
        widgets.hovered.fg_stroke = Stroke::new(1.0_f32, TEXT);
        widgets.hovered.corner_radius = radius;
        widgets.hovered.expansion = 0.0;

        widgets.active.weak_bg_fill = SURFACE_ACTIVE;
        widgets.active.bg_fill = SURFACE_ACTIVE;
        widgets.active.bg_stroke = Stroke::new(1.0_f32, ACCENT);
        widgets.active.fg_stroke = Stroke::new(1.0_f32, TEXT);
        widgets.active.corner_radius = radius;
        widgets.active.expansion = 0.0;

        let response = ui.add(
            egui::Button::new(RichText::new(label).font(theme::body_font(theme::TYPE_BODY)))
                .min_size(size),
        );
        paint_focus_ring(ui.painter(), response.rect, radius, response.has_focus());
        response
    })
    .inner
}

/// Repeats the widest digit glyph for `digits` places, so a fixed-width slot
/// stays wide enough even when the UI font uses proportional figures.
pub(crate) fn widest_digit_repeat(
    ui: &egui::Ui,
    font: egui::FontId,
    color: Color32,
    digits: usize,
) -> String {
    let widest = ('0'..='9')
        .max_by(|a, b| {
            let wa = ui
                .painter()
                .layout_no_wrap(a.to_string(), font.clone(), color)
                .size()
                .x;
            let wb = ui
                .painter()
                .layout_no_wrap(b.to_string(), font.clone(), color)
                .size()
                .x;
            wa.total_cmp(&wb)
        })
        .unwrap_or('8');
    widest.to_string().repeat(digits.max(1))
}

/// Paints `text` inside a fixed-width slot measured from `widest`, so changing
/// counters (9 → 10) never push the controls that follow them in a row.
pub(crate) fn fixed_width_label(
    ui: &mut egui::Ui,
    text: &str,
    widest: &str,
    font: egui::FontId,
    color: Color32,
) -> egui::Response {
    let widest_galley = ui
        .painter()
        .layout_no_wrap(widest.to_owned(), font.clone(), color);
    let width = widest_galley.size().x.ceil();
    let height = widest_galley.size().y;
    let (rect, response) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    let galley = ui.painter().layout_no_wrap(text.to_owned(), font, color);
    ui.painter().galley(
        pos2(rect.left(), rect.center().y - galley.size().y * 0.5),
        galley,
        color,
    );
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, ui.is_enabled(), text));
    response
}

pub(crate) fn format_duration(seconds: f64) -> String {
    let seconds = seconds.max(0.0).round() as u64;
    let hours = seconds / 3600;
    let minutes = (seconds % 3600) / 60;
    let secs = seconds % 60;
    if hours > 0 {
        format!("{hours}:{minutes:02}:{secs:02}")
    } else {
        format!("{minutes}:{secs:02}")
    }
}

pub(crate) fn draw_empty(
    painter: &egui::Painter,
    card: egui::Rect,
    count: usize,
    image_count: usize,
    video_count: usize,
    round: Option<&Round>,
    has_recent_chips: bool,
) {
    let has_media = count > 0;
    let complete = round.is_some_and(Round::is_complete);
    let center_x = card.center().x;
    let y_shift = if !has_media && has_recent_chips {
        -24.0
    } else {
        0.0
    };

    let (title, subtitle, pill, pill_color) = if !has_media {
        (
            "READY FOR THE CRINGE?".to_owned(),
            "Drop a folder anywhere, or import one above.\nPhotos and videos. No peeking."
                .to_owned(),
            "ONE AT A TIME · NO REPEATS".to_owned(),
            ACCENT,
        )
    } else if complete {
        let Some(round) = round else {
            return;
        };
        let mut stats = vec![format!(
            "{} {}",
            round.photos_dealt,
            if round.photos_dealt == 1 {
                "photo"
            } else {
                "photos"
            }
        )];
        if round.videos_dealt > 0 {
            stats.push(format!(
                "{} {}",
                round.videos_dealt,
                if round.videos_dealt == 1 {
                    "video"
                } else {
                    "videos"
                }
            ));
        }
        if round.skipped_in_session > 0 {
            stats.push(format!("{} skipped", round.skipped_in_session));
        }
        let duration_note = if round.elapsed_secs >= 1.0 {
            format!(" · {}", format_duration(round.elapsed_secs))
        } else {
            String::new()
        };
        (
            "THAT'S THE WHOLE ROLL".to_owned(),
            format!(
                "{}{duration_note}\nStart a new round for a fresh shuffle.",
                stats.join(" · ")
            ),
            format!("ROUND {} COMPLETE", round.number),
            GOOD,
        )
    } else {
        let number = round.map_or(1, |round| round.number);
        let total = round.map_or(count, |round| round.total);
        let breakdown = match (image_count, video_count) {
            (i, v) if i > 0 && v > 0 => format!(
                "{count} items · {i} {} · {v} {}",
                if i == 1 { "photo" } else { "photos" },
                if v == 1 { "video" } else { "videos" }
            ),
            (i, 0) => format!("{i} {}", if i == 1 { "photo" } else { "photos" }),
            (0, v) => format!("{v} {}", if v == 1 { "video" } else { "videos" }),
            _ => format!("{count} items"),
        };
        (
            "THE DECK IS READY".to_owned(),
            format!("{breakdown} ready to deal.\nHit Deal when everyone is ready."),
            format!("ROUND {number} · {total} ITEMS"),
            ACCENT,
        )
    };

    painter.text(
        pos2(center_x, card.center().y - 46.0 + y_shift),
        Align2::CENTER_CENTER,
        title,
        theme::display_font(theme::TYPE_DISPLAY_MD),
        TEXT,
    );
    painter.text(
        pos2(center_x, card.center().y + 4.0 + y_shift),
        Align2::CENTER_CENTER,
        subtitle,
        theme::body_font(theme::TYPE_BODY),
        MUTED,
    );

    let font = theme::bold_font(theme::TYPE_BADGE);
    let text = pill.to_uppercase();
    let galley = painter.layout_no_wrap(text, font, pill_color);
    let pill_rect = egui::Rect::from_center_size(
        pos2(center_x, card.center().y + 58.0 + y_shift),
        galley.size() + vec2(22.0, 10.0),
    );
    painter.rect(
        pill_rect,
        CornerRadius::same(99),
        Color32::from_rgba_unmultiplied(pill_color.r(), pill_color.g(), pill_color.b(), 18),
        Stroke::new(
            1.0_f32,
            Color32::from_rgba_unmultiplied(pill_color.r(), pill_color.g(), pill_color.b(), 76),
        ),
        StrokeKind::Inside,
    );
    painter.galley(pill_rect.min + vec2(11.0, 5.0), galley, pill_color);
}

pub(crate) fn draw_scanning(
    painter: &egui::Painter,
    card: egui::Rect,
    found: usize,
    elapsed: f32,
    time: f32,
    reduced_motion: bool,
) {
    draw_spinner(
        painter,
        card.center() - vec2(0.0, 32.0),
        if reduced_motion { 0.0 } else { time },
    );

    let dots = if reduced_motion {
        String::new()
    } else {
        ".".repeat(1 + (time * 1.1) as usize % 3)
    };
    painter.text(
        pos2(card.center().x, card.center().y + 22.0),
        Align2::CENTER_CENTER,
        format!("SCANNING THE EVIDENCE{dots}"),
        theme::bold_font(theme::TYPE_UI),
        ACCENT,
    );
    painter.text(
        pos2(card.center().x, card.center().y + 46.0),
        Align2::CENTER_CENTER,
        if found == 0 {
            format!("Looking through subfolders… {:.0}s", elapsed)
        } else {
            format!(
                "{found} {} found · {:.0}s",
                if found == 1 { "file" } else { "files" },
                elapsed
            )
        },
        theme::body_font(theme::TYPE_BODY),
        MUTED,
    );
}

pub(crate) fn draw_loading(
    painter: &egui::Painter,
    card: egui::Rect,
    time: f32,
    is_video: bool,
    reduced_motion: bool,
) {
    draw_spinner(
        painter,
        card.center() - vec2(0.0, 32.0),
        if reduced_motion { 0.0 } else { time },
    );

    let dots = if reduced_motion {
        String::new()
    } else {
        ".".repeat(1 + (time * 1.1) as usize % 3)
    };
    let label = if is_video {
        format!("PREPARING THE VIDEO{dots}")
    } else {
        format!("SHUFFLING THE EVIDENCE{dots}")
    };
    let sublabel = if is_video {
        "Decoding with ffmpeg."
    } else {
        "No peeking."
    };

    painter.text(
        pos2(card.center().x, card.center().y + 22.0),
        Align2::CENTER_CENTER,
        label,
        theme::bold_font(theme::TYPE_UI),
        ACCENT,
    );
    painter.text(
        pos2(card.center().x, card.center().y + 46.0),
        Align2::CENTER_CENTER,
        sublabel,
        theme::body_font(theme::TYPE_BODY),
        MUTED_DIM,
    );
}

pub(crate) fn draw_spinner(painter: &egui::Painter, center: egui::Pos2, time: f32) {
    let radius = 28.0;
    painter.circle_stroke(
        center,
        radius,
        Stroke::new(2.5_f32, Color32::from_white_alpha(16)),
    );

    // Calm, steady rotation (down from 2.4 rad/s to 1.65 rad/s).
    let start = time * 1.65;
    let sweep = TAU * 0.78;
    let segments = 48;
    for index in 0..segments {
        let t0 = index as f32 / segments as f32;
        let t1 = (index + 1) as f32 / segments as f32;
        let angle0 = start + sweep * t0;
        let angle1 = start + sweep * t1;
        let alpha = ((t1.powf(2.0)) * 200.0) as u8;
        painter.line_segment(
            [
                center + vec2(angle0.cos(), angle0.sin()) * radius,
                center + vec2(angle1.cos(), angle1.sin()) * radius,
            ],
            Stroke::new(
                2.5_f32,
                Color32::from_rgba_unmultiplied(ACCENT.r(), ACCENT.g(), ACCENT.b(), alpha),
            ),
        );
    }

    let head = start + sweep;
    painter.circle_filled(
        center + vec2(head.cos(), head.sin()) * radius,
        1.8,
        Color32::from_rgba_unmultiplied(ACCENT.r(), ACCENT.g(), ACCENT.b(), 215),
    );
}

pub(crate) fn fade_color(color: Color32, fade: f32) -> Color32 {
    Color32::from_rgba_unmultiplied(
        color.r(),
        color.g(),
        color.b(),
        (color.a() as f32 * fade).round() as u8,
    )
}

pub(crate) fn display_name(path: &Path) -> String {
    path.file_name()
        .and_then(|name| name.to_str())
        .map(|name| theme::truncate_middle(name, 36))
        .unwrap_or_else(|| "that file".to_owned())
}
