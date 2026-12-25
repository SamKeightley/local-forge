//! Reusable `egui` components matching the `LocalForge` design system.

use egui::epaint::{Mesh, Vertex};
use egui::{
    Align, Button, Color32, CornerRadius, Frame, Layout, Margin, Response, RichText, Stroke, Ui,
    Vec2,
};

use crate::tokens::{BRAND_BLUE, BRAND_TEAL, ON_GRADIENT, Palette, radius, space};

/// Semantic color tone for chips, stat tiles, and alerts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    /// Brand accent tone.
    Primary,
    /// Positive / online / approved tone.
    Success,
    /// Pending / attention tone.
    Warning,
    /// Error / denied / destructive tone.
    Danger,
    /// Neutral muted surface tone.
    Neutral,
}

impl Tone {
    /// Returns `(foreground, background_soft)` colors for `palette`.
    pub const fn colors(self, palette: Palette) -> (Color32, Color32) {
        match self {
            Self::Primary => (palette.primary, palette.primary_soft),
            Self::Success => (palette.success, palette.success_soft),
            Self::Warning => (palette.warning, palette.warning_soft),
            Self::Danger => (palette.danger, palette.danger_soft),
            Self::Neutral => (palette.text_muted, palette.surface_raised),
        }
    }
}

/// Renders a screen or panel section heading with an optional subtitle.
pub fn section_header(ui: &mut Ui, palette: Palette, title: &str, subtitle: Option<&str>) {
    ui.label(RichText::new(title).size(18.0).strong().color(palette.text));
    if let Some(sub) = subtitle {
        ui.label(RichText::new(sub).size(12.5).color(palette.text_muted));
    }
}

/// Renders a standard rounded surface card with hairline border and generous padding.
pub fn card<R>(ui: &mut Ui, palette: Palette, add_contents: impl FnOnce(&mut Ui) -> R) -> R {
    Frame::NONE
        .fill(palette.surface)
        .stroke(Stroke::new(1.0_f32, palette.border))
        .corner_radius(CornerRadius::same(radius::CARD))
        .inner_margin(Margin::same(18))
        .show(ui, add_contents)
        .inner
}

/// Renders a brand-gradient hero card (`BRAND_TEAL` -> `BRAND_BLUE`) for the live
/// connection overview banner.
pub fn hero_card<R>(ui: &mut Ui, add_contents: impl FnOnce(&mut Ui) -> R) -> R {
    let response = Frame::NONE
        .corner_radius(CornerRadius::same(radius::SHEET))
        .inner_margin(Margin::same(22))
        .show(ui, |ui| {
            let rect = ui.max_rect().expand(22.0);
            paint_brand_gradient(ui, rect);
            ui.visuals_mut().override_text_color = Some(ON_GRADIENT);
            add_contents(ui)
        });
    response.inner
}

fn paint_brand_gradient(ui: &Ui, rect: egui::Rect) {
    let painter = ui.painter();
    let rounding = CornerRadius::same(radius::SHEET);
    // Base rounded rect guarantees clean anti-aliased corners; gradient mesh sits inside.
    painter.rect_filled(rect, rounding, BRAND_BLUE);

    let mut mesh = Mesh::default();
    let tl = rect.left_top();
    let tr = rect.right_top();
    let br = rect.right_bottom();
    let bl = rect.left_bottom();

    let white_uv = egui::epaint::WHITE_UV;
    mesh.vertices.push(Vertex {
        pos: tl,
        uv: white_uv,
        color: BRAND_TEAL,
    });
    mesh.vertices.push(Vertex {
        pos: tr,
        uv: white_uv,
        color: BRAND_TEAL,
    });
    mesh.vertices.push(Vertex {
        pos: br,
        uv: white_uv,
        color: BRAND_BLUE,
    });
    mesh.vertices.push(Vertex {
        pos: bl,
        uv: white_uv,
        color: BRAND_BLUE,
    });
    mesh.indices.extend_from_slice(&[0, 1, 2, 0, 2, 3]);
    painter.add(egui::Shape::mesh(mesh));
}

/// Renders a compact semantic pill chip.
pub fn status_chip(ui: &mut Ui, palette: Palette, text: &str, tone: Tone) {
    let (fg, bg) = tone.colors(palette);
    Frame::NONE
        .fill(bg)
        .stroke(Stroke::new(1.0_f32, fg.gamma_multiply(0.45)))
        .corner_radius(CornerRadius::same(radius::PILL))
        .inner_margin(Margin::symmetric(10, 4))
        .show(ui, |ui| {
            ui.label(RichText::new(text).size(11.5).strong().color(fg));
        });
}

/// Renders a compact KPI stat tile inside a grid or horizontal strip.
pub fn stat_tile(ui: &mut Ui, palette: Palette, label: &str, value: &str, tone: Tone) {
    let (fg, _) = tone.colors(palette);
    Frame::NONE
        .fill(palette.surface)
        .stroke(Stroke::new(1.0_f32, palette.border))
        .corner_radius(CornerRadius::same(radius::CARD))
        .inner_margin(Margin::symmetric(14, 12))
        .show(ui, |ui| {
            ui.set_min_width(130.0);
            ui.label(RichText::new(label).size(11.5).color(palette.text_muted));
            ui.add_space(space::XS);
            ui.label(RichText::new(value).size(22.0).strong().color(fg));
        });
}

/// Primary filled action button.
pub fn primary_button(ui: &mut Ui, palette: Palette, label: &str) -> Response {
    let btn = Button::new(RichText::new(label).strong().color(palette.on_primary))
        .fill(palette.primary)
        .stroke(Stroke::NONE)
        .corner_radius(CornerRadius::same(radius::CONTROL))
        .min_size(Vec2::new(0.0, 34.0));
    ui.add(btn)
}

/// Secondary outlined button.
pub fn secondary_button(ui: &mut Ui, palette: Palette, label: &str) -> Response {
    let btn = Button::new(RichText::new(label).color(palette.text))
        .fill(palette.surface_raised)
        .stroke(Stroke::new(1.0_f32, palette.border))
        .corner_radius(CornerRadius::same(radius::CONTROL))
        .min_size(Vec2::new(0.0, 34.0));
    ui.add(btn)
}

/// Destructive / danger button (revoke, remove, deny, stop).
pub fn danger_button(ui: &mut Ui, palette: Palette, label: &str) -> Response {
    let btn = Button::new(RichText::new(label).strong().color(palette.danger))
        .fill(palette.danger_soft)
        .stroke(Stroke::new(1.0_f32, palette.danger.gamma_multiply(0.5)))
        .corner_radius(CornerRadius::same(radius::CONTROL))
        .min_size(Vec2::new(0.0, 34.0));
    ui.add(btn)
}

/// Sidebar navigation row with optional live badge count.
pub fn nav_item(
    ui: &mut Ui,
    palette: Palette,
    label: &str,
    badge: Option<(usize, Tone)>,
    selected: bool,
) -> Response {
    let fill = if selected {
        palette.primary_soft
    } else {
        Color32::TRANSPARENT
    };
    let text_color = if selected {
        palette.primary
    } else {
        palette.text
    };
    let stroke = if selected {
        Stroke::new(1.0_f32, palette.primary.gamma_multiply(0.45))
    } else {
        Stroke::NONE
    };

    let desired = Vec2::new(ui.available_width(), 38.0);
    let (rect, response) = ui.allocate_exact_size(desired, egui::Sense::click());
    let bg = if response.hovered() && !selected {
        palette.surface_raised
    } else {
        fill
    };

    ui.painter().rect(
        rect,
        CornerRadius::same(radius::CONTROL),
        bg,
        stroke,
        egui::StrokeKind::Inside,
    );

    let inner = rect.shrink2(Vec2::new(12.0, 0.0));
    let mut child = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(inner)
            .layout(Layout::left_to_right(Align::Center)),
    );
    child.label(RichText::new(label).size(13.5).strong().color(text_color));

    if let Some((count, tone)) = badge
        && count > 0
    {
        child.with_layout(Layout::right_to_left(Align::Center), |ui| {
            status_chip(ui, palette, &count.to_string(), tone);
        });
    }

    response
}

/// Sunken monospace well displaying a value with a one-click Copy button.
///
/// Returns `true` when the user clicks Copy.
pub fn copy_well(
    ui: &mut Ui,
    palette: Palette,
    label: &str,
    display_value: &str,
    copy_value: &str,
) -> bool {
    let mut copied = false;
    Frame::NONE
        .fill(palette.surface_sunken)
        .stroke(Stroke::new(1.0_f32, palette.border))
        .corner_radius(CornerRadius::same(radius::CONTROL))
        .inner_margin(Margin::symmetric(12, 10))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(
                        RichText::new(label.to_ascii_uppercase())
                            .size(10.5)
                            .color(palette.text_faint),
                    );
                    ui.add_space(2.0);
                    ui.label(
                        RichText::new(display_value)
                            .monospace()
                            .size(13.0)
                            .color(palette.text),
                    );
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if secondary_button(ui, palette, "Copy").clicked() {
                        ui.ctx().copy_text(copy_value.to_owned());
                        copied = true;
                    }
                });
            });
        });
    copied
}
