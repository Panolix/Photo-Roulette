//! Colors, fonts, and small painting helpers shared by the app.

use std::sync::Arc;

use eframe::egui::{
    self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Rect, Stroke,
};

pub const BG: Color32 = Color32::from_rgb(11, 11, 15);
pub const CARD: Color32 = Color32::from_rgb(18, 18, 24);
pub const CARD_BACK: Color32 = Color32::from_rgb(23, 23, 31);
pub const PANEL_HOVER: Color32 = Color32::from_rgb(32, 32, 42);
pub const BORDER: Color32 = Color32::from_rgb(41, 41, 53);
pub const TEXT: Color32 = Color32::from_rgb(246, 243, 237);
pub const MUTED: Color32 = Color32::from_rgb(156, 153, 168);
pub const MUTED_DIM: Color32 = Color32::from_rgb(144, 141, 160);
pub const ACCENT: Color32 = Color32::from_rgb(255, 77, 109);
pub const ACCENT_HOVER: Color32 = Color32::from_rgb(255, 106, 131);
pub const ACCENT_PRESSED: Color32 = Color32::from_rgb(226, 57, 88);
pub const INK: Color32 = Color32::from_rgb(24, 10, 15);
pub const GOOD: Color32 = Color32::from_rgb(190, 235, 130);
pub const DANGER: Color32 = Color32::from_rgb(248, 113, 113);
pub const SURFACE: Color32 = Color32::from_rgb(26, 26, 35);
pub const SURFACE_HOVER: Color32 = Color32::from_rgb(38, 38, 49);
pub const SURFACE_ACTIVE: Color32 = Color32::from_rgb(22, 22, 30);
pub const SURFACE_PRESSED: Color32 = Color32::from_rgb(24, 24, 33);
pub const ELEVATED: Color32 = Color32::from_rgb(20, 20, 28);
pub const ELEVATED_DEEP: Color32 = Color32::from_rgb(19, 19, 26);
pub const TEXT_SOFT: Color32 = Color32::from_rgb(240, 237, 232);
pub const TEXT_SOFT_DIM: Color32 = Color32::from_rgb(228, 225, 220);
pub const NOTICE_INFO_BG: Color32 = Color32::from_rgb(25, 25, 34);
pub const NOTICE_INFO_FG: Color32 = Color32::from_rgb(238, 235, 229);
pub const NOTICE_ERROR_BG: Color32 = Color32::from_rgb(48, 23, 30);
pub const NOTICE_ERROR_BORDER: Color32 = Color32::from_rgb(118, 49, 64);
pub const NOTICE_ERROR_FG: Color32 = Color32::from_rgb(255, 199, 209);
pub const OVERLAY_DARK: Color32 = Color32::from_rgb(8, 8, 12);

pub fn ease_out_calm(t: f32) -> f32 {
    let clamped = t.clamp(0.0, 1.0);
    1.0 - (1.0 - clamped).powi(3)
}

pub fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let mix = |x: u8, y: u8| -> u8 { (x as f32 + (y as f32 - x as f32) * t).round() as u8 };
    Color32::from_rgba_unmultiplied(
        mix(a.r(), b.r()),
        mix(a.g(), b.g()),
        mix(a.b(), b.b()),
        mix(a.a(), b.a()),
    )
}

/// Draw a clean sculpted 6-tooth gear icon (Lucide-style proportions).
pub fn draw_gear_icon(painter: &egui::Painter, center: egui::Pos2, size: f32, color: Color32) {
    let r_outer = size * 0.46;
    let r_inner = size * 0.33;
    let teeth = 6usize;
    let mut points = Vec::with_capacity(teeth * 4);
    for i in 0..teeth {
        let base = (i as f32 / teeth as f32) * std::f32::consts::TAU - std::f32::consts::FRAC_PI_2;
        let step = std::f32::consts::TAU / (teeth as f32 * 4.0);
        for (offset, radius) in [
            (-step * 0.85, r_inner),
            (-step * 0.48, r_outer),
            (step * 0.48, r_outer),
            (step * 0.85, r_inner),
        ] {
            let a = base + offset;
            points.push(center + egui::vec2(a.cos(), a.sin()) * radius);
        }
    }
    painter.add(egui::Shape::closed_line(
        points,
        Stroke::new(1.5_f32, color),
    ));
    painter.circle_stroke(center, size * 0.16, Stroke::new(1.5_f32, color));
}

/// Crisp vector checkbox used where a font glyph would fall back to an OS font.
pub fn draw_checkbox_icon(
    painter: &egui::Painter,
    center: egui::Pos2,
    size: f32,
    checked: bool,
    color: Color32,
) {
    let rect = Rect::from_center_size(center, egui::vec2(size, size));
    let stroke = Stroke::new(1.4_f32, color);
    if checked {
        painter.rect(
            rect,
            CornerRadius::same(3),
            Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 46),
            stroke,
            egui::StrokeKind::Inside,
        );
        let check = vec![
            egui::pos2(rect.left() + size * 0.22, rect.center().y),
            egui::pos2(rect.left() + size * 0.43, rect.bottom() - size * 0.24),
            egui::pos2(rect.right() - size * 0.20, rect.top() + size * 0.24),
        ];
        painter.add(egui::Shape::line(check, Stroke::new(1.6_f32, color)));
    } else {
        painter.rect_stroke(
            rect,
            CornerRadius::same(3),
            stroke,
            egui::StrokeKind::Inside,
        );
    }
}

/// Four corner brackets for fullscreen; inward brackets when already fullscreen.
pub fn draw_fullscreen_icon(
    painter: &egui::Painter,
    center: egui::Pos2,
    size: f32,
    exit: bool,
    color: Color32,
) {
    let half = size * 0.42;
    let stroke = Stroke::new(1.5_f32, color);
    for (sx, sy) in [(-1.0_f32, -1.0_f32), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
        let corner = center + egui::vec2(sx * half, sy * half);
        let arm = if exit { half * 0.9 } else { half * 0.85 };
        let horizontal = corner - egui::vec2(sx * arm, 0.0);
        let vertical = corner - egui::vec2(0.0, sy * arm);
        painter.line_segment([corner, horizontal], stroke);
        painter.line_segment([corner, vertical], stroke);
    }
}

pub fn draw_close_icon(painter: &egui::Painter, center: egui::Pos2, size: f32, color: Color32) {
    let half = size * 0.34;
    let stroke = Stroke::new(1.6_f32, color);
    painter.line_segment(
        [
            center + egui::vec2(-half, -half),
            center + egui::vec2(half, half),
        ],
        stroke,
    );
    painter.line_segment(
        [
            center + egui::vec2(-half, half),
            center + egui::vec2(half, -half),
        ],
        stroke,
    );
}

pub fn draw_pause_icon(painter: &egui::Painter, center: egui::Pos2, size: f32, color: Color32) {
    let bar_w = (size * 0.26).max(2.0);
    let bar_h = size;
    let gap = (size * 0.28).max(2.0);
    let left = center.x - (bar_w * 2.0 + gap) * 0.5;
    for x in [left, left + bar_w + gap] {
        painter.rect_filled(
            Rect::from_min_size(
                egui::pos2(x, center.y - bar_h * 0.5),
                egui::vec2(bar_w, bar_h),
            ),
            CornerRadius::same(1),
            color,
        );
    }
}

// Unified 9-step type scale (all rendered in Space Grotesk for calm visual cohesion).
pub const TYPE_DISPLAY_LG: f32 = 32.0;
pub const TYPE_DISPLAY_MD: f32 = 26.0;
pub const TYPE_DISPLAY_SM: f32 = 23.0;
pub const TYPE_TITLE: f32 = 16.0;
pub const TYPE_CTA: f32 = 14.5;
pub const TYPE_BODY: f32 = 12.5;
pub const TYPE_UI: f32 = 12.0;
pub const TYPE_BADGE: f32 = 11.0;
pub const TYPE_EYEBROW: f32 = 10.5;

/// Single cohesive font family: Space Grotesk Bold for display/headings/wordmark.
pub fn display_font(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("bold".into()))
}

pub fn bold_font(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("bold".into()))
}

pub fn body_font(size: f32) -> FontId {
    FontId::new(size, FontFamily::Proportional)
}

/// Install the bundled Space Grotesk font family and calm dark "photo booth" styling.
pub fn install(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();

    fonts.font_data.insert(
        "body".to_owned(),
        Arc::new(FontData::from_static(include_bytes!(
            "../assets/fonts/SpaceGrotesk-Regular.ttf"
        ))),
    );
    fonts.font_data.insert(
        "body_bold".to_owned(),
        Arc::new(FontData::from_static(include_bytes!(
            "../assets/fonts/SpaceGrotesk-Bold.ttf"
        ))),
    );

    let fallbacks = fonts
        .families
        .get(&FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();

    let mut body = vec!["body".to_owned()];
    body.extend(fallbacks.iter().cloned());
    fonts.families.insert(FontFamily::Proportional, body);

    let mut bold = vec!["body_bold".to_owned(), "body".to_owned()];
    bold.extend(fallbacks.iter().cloned());
    fonts
        .families
        .insert(FontFamily::Name("bold".into()), bold.clone());
    fonts
        .families
        .insert(FontFamily::Name("display".into()), bold);

    ctx.set_fonts(fonts);

    let mut style = (*ctx.style_of(egui::Theme::Dark)).clone();

    let mut visuals = egui::Visuals::dark();
    visuals.panel_fill = BG;
    visuals.window_fill = CARD;
    visuals.window_corner_radius = CornerRadius::same(16);
    visuals.extreme_bg_color = Color32::from_rgb(12, 12, 17);
    visuals.faint_bg_color = CARD_BACK;
    visuals.override_text_color = Some(TEXT);
    visuals.selection.bg_fill = ACCENT;
    visuals.selection.stroke = Stroke::new(1.0_f32, INK);
    visuals.interact_cursor = Some(egui::CursorIcon::PointingHand);

    visuals.widgets.noninteractive.bg_fill = CARD;
    visuals.widgets.noninteractive.weak_bg_fill = CARD;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, BORDER);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, MUTED);
    visuals.widgets.noninteractive.corner_radius = CornerRadius::same(8);

    visuals.widgets.inactive.bg_fill = CARD_BACK;
    visuals.widgets.inactive.weak_bg_fill = CARD_BACK;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, BORDER);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, TEXT);
    visuals.widgets.inactive.corner_radius = CornerRadius::same(8);
    visuals.widgets.inactive.expansion = 0.0;

    visuals.widgets.hovered.bg_fill = PANEL_HOVER;
    visuals.widgets.hovered.weak_bg_fill = PANEL_HOVER;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, ACCENT);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, TEXT);
    visuals.widgets.hovered.corner_radius = CornerRadius::same(8);
    visuals.widgets.hovered.expansion = 0.0;

    visuals.widgets.active.bg_fill = Color32::from_rgb(28, 28, 37);
    visuals.widgets.active.weak_bg_fill = Color32::from_rgb(28, 28, 37);
    visuals.widgets.active.bg_stroke = Stroke::new(1.0_f32, ACCENT);
    visuals.widgets.active.fg_stroke = Stroke::new(1.0_f32, TEXT);
    visuals.widgets.active.corner_radius = CornerRadius::same(8);
    visuals.widgets.active.expansion = 0.0;

    visuals.widgets.open.bg_fill = PANEL_HOVER;
    visuals.widgets.open.weak_bg_fill = PANEL_HOVER;
    visuals.widgets.open.bg_stroke = Stroke::new(1.0_f32, BORDER);
    visuals.widgets.open.fg_stroke = Stroke::new(1.0_f32, TEXT);
    visuals.widgets.open.corner_radius = CornerRadius::same(8);

    style.visuals = visuals;
    style.spacing.item_spacing = egui::vec2(10.0, 8.0);
    style.spacing.button_padding = egui::vec2(14.0, 8.0);
    style.spacing.interact_size.y = 32.0;
    style.animation_time = 0.20;
    style.text_styles = [
        (egui::TextStyle::Heading, bold_font(TYPE_TITLE)),
        (egui::TextStyle::Body, body_font(TYPE_BODY)),
        (egui::TextStyle::Button, bold_font(TYPE_UI)),
        (egui::TextStyle::Small, body_font(TYPE_BADGE)),
        (
            egui::TextStyle::Monospace,
            FontId::new(TYPE_UI, FontFamily::Monospace),
        ),
    ]
    .into();

    ctx.set_style_of(egui::Theme::Dark, style);
}

/// Fit a rectangle with the given width/height ratio inside `container`.
pub fn fit_rect(container: Rect, aspect: f32) -> Rect {
    if container.width() <= 0.0 || container.height() <= 0.0 || aspect <= 0.0 {
        return container;
    }

    let container_aspect = container.width() / container.height();
    let size = if aspect > container_aspect {
        egui::vec2(container.width(), container.width() / aspect)
    } else {
        egui::vec2(container.height() * aspect, container.height())
    };

    Rect::from_center_size(container.center(), size)
}

/// Little crop marks in the corners of the photo stage.
pub fn corner_marks(painter: &egui::Painter, rect: Rect) {
    let rect = rect.shrink(14.0);
    let color = Color32::from_rgba_unmultiplied(ACCENT.r(), ACCENT.g(), ACCENT.b(), 107);
    let stroke = Stroke::new(1.5_f32, color);
    let len = 14.0;

    for (corner, x_dir, y_dir) in [
        (rect.left_top(), 1.0, 1.0),
        (rect.right_top(), -1.0, 1.0),
        (rect.left_bottom(), 1.0, -1.0),
        (rect.right_bottom(), -1.0, -1.0),
    ] {
        painter.line_segment([corner, corner + egui::vec2(len * x_dir, 0.0)], stroke);
        painter.line_segment([corner, corner + egui::vec2(0.0, len * y_dir)], stroke);
    }
}

/// Keep long folder and file names readable in tight spaces.
pub fn truncate_middle(text: &str, max_chars: usize) -> String {
    let count = text.chars().count();
    if count <= max_chars || max_chars < 6 {
        return text.to_owned();
    }

    let keep = max_chars - 1;
    let head_len = keep.div_ceil(2);
    let tail_len = keep - head_len;
    let head: String = text.chars().take(head_len).collect();
    let tail: String = text.chars().skip(count - tail_len).collect();
    format!("{head}…{tail}")
}
