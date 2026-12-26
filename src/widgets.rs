use std::path::Path;

use eframe::egui::{
    self, Align2, Color32, CornerRadius, RichText, Stroke, StrokeKind, Vec2, pos2, vec2,
};

use crate::deck::Round;
use crate::theme::{
    self, ACCENT, ACCENT_HOVER, ACCENT_PRESSED, BORDER, CARD_BACK, GOOD, INK, MUTED, MUTED_DIM,
    TEXT,
};

const TAU: f32 = std::f32::consts::TAU;

pub(crate) fn primary_button(
    ui: &mut egui::Ui,
    label: &str,
    size: Vec2,
    enabled: bool,
) -> egui::Response {
    ui.scope(|ui| {
        let widgets = &mut ui.style_mut().visuals.widgets;

        widgets.noninteractive.weak_bg_fill = CARD_BACK;
        widgets.noninteractive.bg_fill = CARD_BACK;
        widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, BORDER);
        widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, MUTED);
        widgets.noninteractive.corner_radius = CornerRadius::same(15);

        widgets.inactive.weak_bg_fill = ACCENT;
        widgets.inactive.bg_fill = ACCENT;
        widgets.inactive.bg_stroke = Stroke::NONE;
        widgets.inactive.fg_stroke = Stroke::new(1.0_f32, INK);
        widgets.inactive.corner_radius = CornerRadius::same(15);
        widgets.inactive.expansion = 0.0;

        widgets.hovered.weak_bg_fill = ACCENT_HOVER;
        widgets.hovered.bg_fill = ACCENT_HOVER;
        widgets.hovered.bg_stroke = Stroke::NONE;
        widgets.hovered.fg_stroke = Stroke::new(1.0_f32, INK);
        widgets.hovered.corner_radius = CornerRadius::same(15);
        widgets.hovered.expansion = 0.0;

        widgets.active.weak_bg_fill = ACCENT_PRESSED;
        widgets.active.bg_fill = ACCENT_PRESSED;
        widgets.active.bg_stroke = Stroke::NONE;
        widgets.active.fg_stroke = Stroke::new(1.0_f32, INK);
        widgets.active.corner_radius = CornerRadius::same(15);
        widgets.active.expansion = 0.0;

        let button = egui::Button::new(
            RichText::new(label)
                .font(theme::bold_font(15.0))
                .extra_letter_spacing(1.2),
        )
        .min_size(size);

        let response = ui.add_enabled(enabled, button);
        if enabled {
            let top = response.rect.top() + 1.0;
            ui.painter().line_segment(
                [
                    pos2(response.rect.left() + 18.0, top),
                    pos2(response.rect.right() - 18.0, top),
                ],
                Stroke::new(1.0_f32, Color32::from_white_alpha(36)),
            );
        }
        response
    })
    .inner
}

pub(crate) fn secondary_button(ui: &mut egui::Ui, label: &str, size: Vec2) -> egui::Response {
    ui.scope(|ui| {
        let widgets = &mut ui.style_mut().visuals.widgets;

        widgets.inactive.weak_bg_fill = Color32::from_rgb(26, 26, 35);
        widgets.inactive.bg_fill = Color32::from_rgb(26, 26, 35);
        widgets.inactive.bg_stroke = Stroke::new(1.0_f32, BORDER);
        widgets.inactive.fg_stroke = Stroke::new(1.0_f32, TEXT);
        widgets.inactive.corner_radius = CornerRadius::same(10);
        widgets.inactive.expansion = 0.0;

        widgets.hovered.weak_bg_fill = Color32::from_rgb(38, 38, 49);
        widgets.hovered.bg_fill = Color32::from_rgb(38, 38, 49);
        widgets.hovered.bg_stroke = Stroke::new(1.0_f32, ACCENT);
        widgets.hovered.fg_stroke = Stroke::new(1.0_f32, TEXT);
        widgets.hovered.corner_radius = CornerRadius::same(10);
        widgets.hovered.expansion = 0.0;

        widgets.active.weak_bg_fill = Color32::from_rgb(22, 22, 30);
        widgets.active.bg_fill = Color32::from_rgb(22, 22, 30);
        widgets.active.bg_stroke = Stroke::new(1.0_f32, ACCENT);
        widgets.active.fg_stroke = Stroke::new(1.0_f32, TEXT);
        widgets.active.corner_radius = CornerRadius::same(10);
        widgets.active.expansion = 0.0;

        ui.add(
            egui::Button::new(
                RichText::new(label)
                    .font(theme::bold_font(11.5))
                    .extra_letter_spacing(1.2),
            )
            .min_size(size),
        )
    })
    .inner
}

pub(crate) fn text_button(ui: &mut egui::Ui, label: &str) -> egui::Response {
    ui.scope(|ui| {
        ui.spacing_mut().button_padding = vec2(4.0, 3.0);
        let widgets = &mut ui.style_mut().visuals.widgets;

        widgets.inactive.weak_bg_fill = Color32::TRANSPARENT;
        widgets.inactive.bg_stroke = Stroke::NONE;
        widgets.inactive.fg_stroke = Stroke::new(1.0_f32, MUTED);
        widgets.inactive.expansion = 0.0;

        widgets.hovered.weak_bg_fill = Color32::TRANSPARENT;
        widgets.hovered.bg_stroke = Stroke::NONE;
        widgets.hovered.fg_stroke = Stroke::new(1.0_f32, TEXT);
        widgets.hovered.expansion = 0.0;

        widgets.active.weak_bg_fill = Color32::TRANSPARENT;
        widgets.active.bg_stroke = Stroke::NONE;
        widgets.active.fg_stroke = Stroke::new(1.0_f32, ACCENT);
        widgets.active.expansion = 0.0;

        ui.add(
            egui::Button::new(
                RichText::new(label)
                    .font(theme::bold_font(10.5))
                    .extra_letter_spacing(1.0),
            )
            .frame(false),
        )
    })
    .inner
}

pub(crate) fn chip_button(ui: &mut egui::Ui, label: &str, selected: bool) -> egui::Response {
    let fill = if selected {
        Color32::from_rgba_unmultiplied(ACCENT.r(), ACCENT.g(), ACCENT.b(), 32)
    } else {
        CARD_BACK
    };
    let stroke_color = if selected { ACCENT } else { BORDER };
    let text_color = if selected { TEXT } else { MUTED };

    ui.add(
        egui::Button::new(
            RichText::new(label)
                .font(theme::bold_font(10.0))
                .color(text_color)
                .extra_letter_spacing(0.8),
        )
        .fill(fill)
        .stroke(Stroke::new(1.0_f32, stroke_color))
        .corner_radius(CornerRadius::same(7)),
    )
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
    round: Option<&Round>,
) {
    let has_media = count > 0;
    let complete = round.is_some_and(Round::is_complete);
    let center_x = card.center().x;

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
        (
            "THE DECK IS READY".to_owned(),
            format!(
                "{count} {} ready to deal.\nHit the button below when everyone is ready.",
                if count == 1 { "item" } else { "items" }
            ),
            format!("ROUND {number} · {total} ITEMS"),
            ACCENT,
        )
    };

    painter.text(
        pos2(center_x, card.center().y - 46.0),
        Align2::CENTER_CENTER,
        title,
        theme::display_font(28.0),
        TEXT,
    );
    painter.text(
        pos2(center_x, card.center().y + 2.0),
        Align2::CENTER_CENTER,
        subtitle,
        theme::body_font(13.0),
        MUTED,
    );

    let font = theme::bold_font(9.5);
    let text = pill.to_uppercase();
    let galley = painter.layout_no_wrap(text, font, pill_color);
    let pill_rect = egui::Rect::from_center_size(
        pos2(center_x, card.center().y + 54.0),
        galley.size() + vec2(20.0, 10.0),
    );
    painter.rect(
        pill_rect,
        CornerRadius::same(99),
        Color32::from_rgba_unmultiplied(pill_color.r(), pill_color.g(), pill_color.b(), 16),
        Stroke::new(
            1.0_f32,
            Color32::from_rgba_unmultiplied(pill_color.r(), pill_color.g(), pill_color.b(), 70),
        ),
        StrokeKind::Inside,
    );
    painter.galley(pill_rect.min + vec2(10.0, 5.0), galley, pill_color);
}

pub(crate) fn draw_scanning(
    painter: &egui::Painter,
    card: egui::Rect,
    found: usize,
    elapsed: f32,
    time: f32,
) {
    draw_spinner(painter, card.center() - vec2(0.0, 32.0), time);

    let dots = ".".repeat(1 + (time * 2.5) as usize % 3);
    painter.text(
        pos2(card.center().x, card.center().y + 22.0),
        Align2::CENTER_CENTER,
        format!("SCANNING THE EVIDENCE{dots}"),
        theme::bold_font(11.0),
        ACCENT,
    );
    painter.text(
        pos2(card.center().x, card.center().y + 44.0),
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
        theme::body_font(11.0),
        MUTED,
    );
}

pub(crate) fn draw_loading(painter: &egui::Painter, card: egui::Rect, time: f32, is_video: bool) {
    draw_spinner(painter, card.center() - vec2(0.0, 32.0), time);

    let dots = ".".repeat(1 + (time * 2.5) as usize % 3);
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
        theme::bold_font(11.0),
        ACCENT,
    );
    painter.text(
        pos2(card.center().x, card.center().y + 44.0),
        Align2::CENTER_CENTER,
        sublabel,
        theme::body_font(11.0),
        MUTED_DIM,
    );
}

pub(crate) fn draw_spinner(painter: &egui::Painter, center: egui::Pos2, time: f32) {
    let radius = 30.0;
    painter.circle_stroke(
        center,
        radius,
        Stroke::new(3.0_f32, Color32::from_white_alpha(18)),
    );

    let start = time * 2.4;
    let sweep = TAU * 0.82;
    let segments = 48;
    for index in 0..segments {
        let t0 = index as f32 / segments as f32;
        let t1 = (index + 1) as f32 / segments as f32;
        let angle0 = start + sweep * t0;
        let angle1 = start + sweep * t1;
        let alpha = ((t1.powf(2.2)) * 235.0) as u8;
        painter.line_segment(
            [
                center + vec2(angle0.cos(), angle0.sin()) * radius,
                center + vec2(angle1.cos(), angle1.sin()) * radius,
            ],
            Stroke::new(
                3.0_f32,
                Color32::from_rgba_unmultiplied(ACCENT.r(), ACCENT.g(), ACCENT.b(), alpha),
            ),
        );
    }

    let head = start + sweep;
    painter.circle_filled(center + vec2(head.cos(), head.sin()) * radius, 2.2, ACCENT);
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
