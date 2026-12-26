//! Reusable `egui` components engineered from the `LocalForge` UI/UX & HCI Playbook.
//!
//! Enforces perceptual surface elevation, subtle top-edge specular rim lighting,
//! concentric corner radii, true rounded-rect GPU gradients, full-surface
//! hit testing (zero dead zones), and color-vision-deficiency-safe status cues.

use egui::{
    Align, Button, Color32, CornerRadius, CursorIcon, Frame, Layout, Margin, Rect, Response,
    RichText, Sense, Stroke, Ui, Vec2, pos2, vec2,
};

use crate::fonts::TextRole;
use crate::icons::Icon;
use crate::tokens::{BRAND_BLUE, BRAND_TEAL, ON_GRADIENT, Palette, radius, space};

/// Semantic color tone for chips, stat tiles, status dots, and alerts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    /// Brand accent tone.
    Primary,
    /// Positive / online / verified tone.
    Success,
    /// Pending / caution tone.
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

/// Paints a crisp `1px` specular top-edge highlight inside an elevated container,
/// inset past its curved corners so it never pokes outside the border radius.
fn paint_specular_top_rim(painter: &egui::Painter, rect: Rect, corner_r: u8, color: Color32) {
    let inset = f32::from(corner_r).max(6.0);
    if rect.width() <= inset * 2.0 {
        return;
    }
    let y = rect.top() + 1.0;
    painter.line_segment(
        [pos2(rect.left() + inset, y), pos2(rect.right() - inset, y)],
        Stroke::new(1.0_f32, color),
    );
}

/// Renders a page-level header with crisp typographic hierarchy.
pub fn page_header(ui: &mut Ui, palette: Palette, title: &str, subtitle: &str) {
    ui.label(TextRole::Title.text(title).color(palette.text));
    ui.add_space(2.0);
    ui.label(TextRole::BodySmall.text(subtitle).color(palette.text_muted));
}

/// Renders a card-level section heading with optional subtitle.
pub fn section_header(ui: &mut Ui, palette: Palette, title: &str, subtitle: Option<&str>) {
    ui.label(TextRole::Section.text(title).color(palette.text));
    if let Some(sub) = subtitle {
        ui.add_space(2.0);
        ui.label(TextRole::BodySmall.text(sub).color(palette.text_muted));
    }
}

/// Renders a standard elevated surface card spanning 100% of available width
/// with hairline border, generous `20 pt` padding, and top-edge specular rim lighting.
pub fn card<R>(ui: &mut Ui, palette: Palette, add_contents: impl FnOnce(&mut Ui) -> R) -> R {
    let prepared = Frame::NONE
        .fill(palette.surface)
        .stroke(Stroke::new(1.0_f32, palette.border))
        .corner_radius(CornerRadius::same(radius::CARD))
        .inner_margin(Margin::same(20))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add_contents(ui)
        });
    paint_specular_top_rim(
        ui.painter(),
        prepared.response.rect,
        radius::CARD,
        palette.specular_top,
    );
    prepared.inner
}

/// Renders a silky-smooth rounded brand-gradient hero card (`BRAND_TEAL` -> `BRAND_BLUE`)
/// tessellated as a true rounded-rectangle GPU triangle fan with zero corner artifacts.
pub fn hero_card<R>(ui: &mut Ui, add_contents: impl FnOnce(&mut Ui) -> R) -> R {
    let margin = 24_i8;
    let frame_resp = Frame::NONE
        .corner_radius(CornerRadius::same(radius::SHEET))
        .inner_margin(Margin::same(margin))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            let layer_idx = ui.painter().add(egui::Shape::Noop);
            ui.visuals_mut().override_text_color = Some(ON_GRADIENT);
            let val = add_contents(ui);
            (val, layer_idx)
        });

    let full_rect = frame_resp.response.rect;
    let (val, layer_idx) = frame_resp.inner;
    let shapes = build_rounded_gradient_shapes(full_rect, radius::SHEET);
    ui.painter().set(layer_idx, egui::Shape::Vec(shapes));
    val
}

#[allow(clippy::suboptimal_flops)]
fn build_rounded_gradient_shapes(rect: Rect, corner_r: u8) -> Vec<egui::Shape> {
    let r = f32::from(corner_r)
        .min(rect.width() * 0.5)
        .min(rect.height() * 0.5);
    let h = rect.height().max(1.0);
    let color_at_y = |y: f32| -> Color32 {
        let t = ((y - rect.top()) / h).clamp(0.0, 1.0);
        lerp_color(BRAND_TEAL, BRAND_BLUE, t)
    };

    let segs_per_corner = 16_u8;
    let mut perimeter: Vec<egui::Pos2> = Vec::with_capacity(usize::from(segs_per_corner) * 4 + 4);
    let corners = [
        (
            pos2(rect.right() - r, rect.top() + r),
            -std::f32::consts::FRAC_PI_2,
            0.0_f32,
        ),
        (
            pos2(rect.right() - r, rect.bottom() - r),
            0.0_f32,
            std::f32::consts::FRAC_PI_2,
        ),
        (
            pos2(rect.left() + r, rect.bottom() - r),
            std::f32::consts::FRAC_PI_2,
            std::f32::consts::PI,
        ),
        (
            pos2(rect.left() + r, rect.top() + r),
            std::f32::consts::PI,
            std::f32::consts::PI * 1.5,
        ),
    ];

    for (center, start_a, end_a) in corners {
        for step in 0..=segs_per_corner {
            let frac = f32::from(step) / f32::from(segs_per_corner);
            let angle = start_a + (end_a - start_a) * frac;
            perimeter.push(pos2(center.x + angle.cos() * r, center.y + angle.sin() * r));
        }
    }

    let mut mesh = egui::epaint::Mesh::default();
    let white_uv = egui::epaint::WHITE_UV;
    let center = rect.center();
    mesh.vertices.push(egui::epaint::Vertex {
        pos: center,
        uv: white_uv,
        color: color_at_y(center.y),
    });

    for &pt in &perimeter {
        mesh.vertices.push(egui::epaint::Vertex {
            pos: pt,
            uv: white_uv,
            color: color_at_y(pt.y),
        });
    }

    let count = u32::try_from(perimeter.len()).unwrap_or(0);
    for i in 0..count {
        let next = if i + 1 == count { 1 } else { i + 2 };
        mesh.indices.extend_from_slice(&[0, i + 1, next]);
    }

    let mut shapes = vec![
        egui::Shape::mesh(mesh),
        egui::Shape::rect_stroke(
            rect,
            CornerRadius::same(corner_r),
            Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 36)),
            egui::StrokeKind::Inside,
        ),
    ];

    let inset = f32::from(corner_r).max(8.0);
    if rect.width() > inset * 2.0 {
        let y = rect.top() + 1.0;
        shapes.push(egui::Shape::line_segment(
            [pos2(rect.left() + inset, y), pos2(rect.right() - inset, y)],
            Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 72)),
        ));
    }

    shapes
}

fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let mix =
        |x: u8, y: u8| -> u8 { f32::from(x).mul_add(1.0 - t, f32::from(y) * t).round() as u8 };
    Color32::from_rgb(mix(a.r(), b.r()), mix(a.g(), b.g()), mix(a.b(), b.b()))
}

/// Renders a live semantic status indicator dot with soft halo and text label
/// (redundant CVD-safe color + shape + text cue).
pub fn status_dot(ui: &mut Ui, palette: Palette, tone: Tone, label: &str) {
    let (fg, _) = tone.colors(palette);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 7.0;
        let (rect, _) = ui.allocate_exact_size(vec2(12.0, 12.0), Sense::hover());
        ui.painter()
            .circle_filled(rect.center(), 6.0, fg.gamma_multiply(0.24));
        ui.painter().circle_filled(rect.center(), 3.4, fg);
        ui.label(TextRole::Caption.text(label).color(fg));
    });
}

/// Renders a compact semantic pill chip.
pub fn status_chip(ui: &mut Ui, palette: Palette, text: &str, tone: Tone) {
    let (fg, bg) = tone.colors(palette);
    Frame::NONE
        .fill(bg)
        .stroke(Stroke::new(1.0_f32, fg.gamma_multiply(0.38)))
        .corner_radius(CornerRadius::same(radius::PILL))
        .inner_margin(Margin::symmetric(9, 3))
        .show(ui, |ui| {
            ui.label(TextRole::Caption.text(text).color(fg));
        });
}

/// Renders a subtle keyboard shortcut keycap pill (e.g., `Ctrl K`, `Esc`).
pub fn kbd_chip(ui: &mut Ui, palette: Palette, keys: &str) {
    Frame::NONE
        .fill(palette.surface_sunken)
        .stroke(Stroke::new(1.0_f32, palette.border))
        .corner_radius(CornerRadius::same(radius::SEGMENT))
        .inner_margin(Margin::symmetric(6, 2))
        .show(ui, |ui| {
            ui.label(TextRole::MonoSmall.text(keys).color(palette.text_faint));
        });
}

/// Renders a full-surface clickable Command Palette search pill (`Ctrl K`)
/// painted directly via [`egui::Painter`] so text never blocks clicks.
pub fn command_trigger_pill(ui: &mut Ui, palette: Palette, width: f32) -> Response {
    let desired = vec2(width.max(150.0), 32.0);
    let (rect, resp) = ui.allocate_exact_size(desired, Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);

    let bg = if resp.hovered() {
        palette.surface_raised
    } else {
        palette.surface_sunken
    };
    let border = if resp.has_focus() {
        palette.primary
    } else if resp.hovered() {
        palette.border_strong
    } else {
        palette.border
    };
    let text_color = if resp.hovered() {
        palette.text
    } else {
        palette.text_muted
    };

    let painter = ui.painter();
    painter.rect(
        rect,
        CornerRadius::same(radius::CONTROL),
        bg,
        Stroke::new(1.0_f32, border),
        egui::StrokeKind::Inside,
    );

    Icon::Search.paint(
        painter,
        pos2(rect.left() + 16.0, rect.center().y),
        13.0,
        text_color,
    );

    let prompt = if width >= 220.0 {
        "Search or jump…"
    } else {
        "Commands…"
    };
    painter.text(
        pos2(rect.left() + 30.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        prompt,
        TextRole::BodySmall.font(),
        text_color,
    );

    let hint = if cfg!(target_os = "macos") {
        "Cmd K"
    } else {
        "Ctrl K"
    };
    let galley = painter.layout_no_wrap(
        hint.to_owned(),
        TextRole::MonoSmall.font(),
        palette.text_faint,
    );
    let chip_w = galley.size().x + 12.0;
    let chip_h = 20.0_f32;
    let chip_rect = Rect::from_min_size(
        pos2(
            rect.right() - chip_w - 6.0,
            chip_h.mul_add(-0.5, rect.center().y),
        ),
        vec2(chip_w, chip_h),
    );
    painter.rect(
        chip_rect,
        CornerRadius::same(5),
        palette.surface,
        Stroke::new(1.0_f32, palette.border),
        egui::StrokeKind::Inside,
    );
    painter.galley(
        pos2(
            galley.size().x.mul_add(-0.5, chip_rect.center().x),
            galley.size().y.mul_add(-0.5, chip_rect.center().y),
        ),
        galley,
        palette.text_faint,
    );

    resp
}

/// Renders a full-width Bento KPI stat tile with concentric icon badge and specular rim.
pub fn stat_tile(ui: &mut Ui, palette: Palette, label: &str, value: &str, icon: Icon, tone: Tone) {
    let (fg, soft) = tone.colors(palette);
    let prepared = Frame::NONE
        .fill(palette.surface)
        .stroke(Stroke::new(1.0_f32, palette.border))
        .corner_radius(CornerRadius::same(radius::CARD))
        .inner_margin(Margin::symmetric(16, 14))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(TextRole::Caption.text(label).color(palette.text_muted));
                    ui.add_space(4.0);
                    ui.label(TextRole::StatValue.text(value).color(palette.text));
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let (rect, _) = ui.allocate_exact_size(Vec2::splat(34.0), Sense::hover());
                    ui.painter()
                        .rect_filled(rect, CornerRadius::same(radius::WELL), soft);
                    icon.paint(ui.painter(), rect.center(), 17.0, fg);
                });
            });
        });
    paint_specular_top_rim(
        ui.painter(),
        prepared.response.rect,
        radius::CARD,
        palette.specular_top,
    );
}

/// Smooth animated macOS/iOS-style pill toggle switch.
pub fn toggle_switch(ui: &mut Ui, palette: Palette, on: &mut bool) -> Response {
    let desired = vec2(40.0, 22.0);
    let (rect, mut response) = ui.allocate_exact_size(desired, Sense::click());
    response = response.on_hover_cursor(CursorIcon::PointingHand);
    if response.clicked() {
        *on = !*on;
        response.mark_changed();
    }

    let t = ui.ctx().animate_bool(response.id, *on);
    let bg = if *on {
        palette.primary
    } else {
        palette.surface_sunken
    };
    let border = if response.has_focus() || *on {
        palette.primary
    } else if response.hovered() {
        palette.primary.gamma_multiply(0.75)
    } else {
        palette.border_strong
    };

    ui.painter().rect(
        rect,
        CornerRadius::same(radius::PILL),
        bg,
        Stroke::new(1.0_f32, border),
        egui::StrokeKind::Inside,
    );

    let r = rect.height().mul_add(0.5, -3.0);
    let cx = egui::lerp((rect.left() + r + 3.0)..=(rect.right() - r - 3.0), t);
    let thumb_color = if *on {
        palette.on_primary
    } else {
        palette.text_muted
    };
    ui.painter()
        .circle_filled(pos2(cx, rect.center().y), r, thumb_color);

    response
}

/// Inline segmented control allowing 1-click switching between `2–4` mutually exclusive options.
///
/// Always lays out options left-to-right even when placed inside a right-to-left container.
pub fn segmented_control<T: Copy + PartialEq>(
    ui: &mut Ui,
    palette: Palette,
    current: &mut T,
    options: &[(T, &str)],
) -> bool {
    let mut changed = false;
    Frame::NONE
        .fill(palette.surface_sunken)
        .stroke(Stroke::new(1.0_f32, palette.border))
        .corner_radius(CornerRadius::same(radius::CONTROL))
        .inner_margin(Margin::same(3))
        .show(ui, |ui| {
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                for &(value, label) in options {
                    let active = *current == value;
                    let fill = if active {
                        palette.surface_raised
                    } else {
                        Color32::TRANSPARENT
                    };
                    let fg = if active {
                        palette.text
                    } else {
                        palette.text_muted
                    };
                    let stroke = if active {
                        Stroke::new(1.0_f32, palette.border)
                    } else {
                        Stroke::NONE
                    };
                    let btn = Button::new(TextRole::Caption.text(label).color(fg))
                        .fill(fill)
                        .stroke(stroke)
                        .corner_radius(CornerRadius::same(radius::SEGMENT))
                        .min_size(vec2(0.0, 26.0));
                    if ui
                        .add(btn)
                        .on_hover_cursor(CursorIcon::PointingHand)
                        .clicked()
                        && !active
                    {
                        *current = value;
                        changed = true;
                    }
                }
            });
        });
    changed
}

/// Primary filled action button (reserved for the single highest-priority CTA per view).
pub fn primary_button(ui: &mut Ui, palette: Palette, label: &str) -> Response {
    let btn = Button::new(TextRole::LabelStrong.text(label).color(palette.on_primary))
        .fill(palette.primary)
        .stroke(Stroke::NONE)
        .corner_radius(CornerRadius::same(radius::CONTROL))
        .min_size(vec2(0.0, 34.0));
    ui.add(btn).on_hover_cursor(CursorIcon::PointingHand)
}

/// Secondary outlined button.
pub fn secondary_button(ui: &mut Ui, palette: Palette, label: &str) -> Response {
    let btn = Button::new(TextRole::BodySmall.text(label).color(palette.text))
        .fill(palette.surface_raised)
        .stroke(Stroke::new(1.0_f32, palette.border))
        .corner_radius(CornerRadius::same(radius::CONTROL))
        .min_size(vec2(0.0, 34.0));
    ui.add(btn).on_hover_cursor(CursorIcon::PointingHand)
}

/// Destructive / danger button (revoke, remove, deny, stop).
pub fn danger_button(ui: &mut Ui, palette: Palette, label: &str) -> Response {
    let btn = Button::new(TextRole::LabelStrong.text(label).color(palette.danger))
        .fill(palette.danger_soft)
        .stroke(Stroke::new(1.0_f32, palette.danger.gamma_multiply(0.42)))
        .corner_radius(CornerRadius::same(radius::CONTROL))
        .min_size(vec2(0.0, 34.0));
    ui.add(btn).on_hover_cursor(CursorIcon::PointingHand)
}

/// Architectural sidebar navigation row painted directly so 100% of its hit
/// surface (icon, text, shortcut hint, and badge) responds with zero dead zones.
pub fn nav_item(
    ui: &mut Ui,
    palette: Palette,
    icon: Icon,
    label: &str,
    badge: Option<(usize, Tone)>,
    shortcut: Option<&str>,
    selected: bool,
) -> Response {
    let desired = vec2(ui.available_width(), 38.0);
    let (rect, response) = ui.allocate_exact_size(desired, Sense::click());
    let response = response.on_hover_cursor(CursorIcon::PointingHand);

    let bg = if selected {
        palette.primary_soft
    } else if response.hovered() {
        palette.surface_raised
    } else {
        Color32::TRANSPARENT
    };
    let icon_color = if selected {
        palette.primary
    } else if response.hovered() {
        palette.text
    } else {
        palette.text_muted
    };
    let text_color = if selected || response.hovered() {
        palette.text
    } else {
        palette.text_muted
    };

    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(radius::CONTROL), bg);
    if response.has_focus() {
        painter.rect_stroke(
            rect,
            CornerRadius::same(radius::CONTROL),
            Stroke::new(1.5_f32, palette.primary),
            egui::StrokeKind::Inside,
        );
    }

    if selected {
        let rail = Rect::from_min_size(
            pos2(rect.left() + 2.0, rect.top() + 8.0),
            vec2(3.0, rect.height() - 16.0),
        );
        painter.rect_filled(rail, CornerRadius::same(2), palette.primary);
    }

    let icon_center = pos2(rect.left() + 22.0, rect.center().y);
    icon.paint(painter, icon_center, 16.0, icon_color);

    let font = if selected {
        TextRole::LabelStrong.font()
    } else {
        TextRole::Body.font()
    };
    painter.text(
        pos2(rect.left() + 40.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        label,
        font,
        text_color,
    );

    if let Some((count, tone)) = badge
        && count > 0
    {
        let (fg, soft) = tone.colors(palette);
        let text = count.to_string();
        let galley = painter.layout_no_wrap(text, TextRole::Caption.font(), fg);
        let pill_w = (galley.size().x + 14.0).max(24.0);
        let pill_h = 20.0_f32;
        let pill_rect = Rect::from_min_size(
            pos2(
                rect.right() - pill_w - 10.0,
                pill_h.mul_add(-0.5, rect.center().y),
            ),
            vec2(pill_w, pill_h),
        );
        painter.rect(
            pill_rect,
            CornerRadius::same(radius::PILL),
            soft,
            Stroke::new(1.0_f32, fg.gamma_multiply(0.45)),
            egui::StrokeKind::Inside,
        );
        painter.galley(
            pos2(
                galley.size().x.mul_add(-0.5, pill_rect.center().x),
                galley.size().y.mul_add(-0.5, pill_rect.center().y),
            ),
            galley,
            fg,
        );
    } else if let Some(key) = shortcut
        && (response.hovered() || selected)
    {
        painter.text(
            pos2(rect.right() - 12.0, rect.center().y),
            egui::Align2::RIGHT_CENTER,
            key,
            TextRole::MonoSmall.font(),
            palette.text_faint,
        );
    }

    response
}

/// Full-surface clickable list item row for Master-Detail views and Command Palettes
/// painted directly via [`egui::Painter`] so text never intercepts clicks.
#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
pub fn command_row(
    ui: &mut Ui,
    palette: Palette,
    icon: Icon,
    title: &str,
    subtitle: &str,
    shortcut: Option<&str>,
    selected: bool,
) -> Response {
    let desired = vec2(ui.available_width(), 44.0);
    let (rect, resp) = ui.allocate_exact_size(desired, Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);

    let bg = if selected {
        palette.primary_soft
    } else if resp.hovered() {
        palette.surface_raised
    } else {
        Color32::TRANSPARENT
    };
    let fg = if selected || resp.hovered() {
        palette.text
    } else {
        palette.text_muted
    };
    let icon_fg = if selected { palette.primary } else { fg };

    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(radius::CONTROL), bg);
    if resp.has_focus() {
        painter.rect_stroke(
            rect,
            CornerRadius::same(radius::CONTROL),
            Stroke::new(1.5_f32, palette.primary),
            egui::StrokeKind::Inside,
        );
    }
    if selected {
        let rail = Rect::from_min_size(
            pos2(rect.left() + 2.0, rect.top() + 9.0),
            vec2(3.0, rect.height() - 18.0),
        );
        painter.rect_filled(rail, CornerRadius::same(2), palette.primary);
    }

    icon.paint(
        painter,
        pos2(rect.left() + 22.0, rect.center().y),
        15.0,
        icon_fg,
    );

    let right_reserve = if shortcut.is_some() { 52.0 } else { 12.0 };
    let text_clip = Rect::from_min_max(
        pos2(rect.left() + 40.0, rect.top()),
        pos2(
            (rect.right() - right_reserve).max(rect.left() + 44.0),
            rect.bottom(),
        ),
    );
    let clipped = painter.with_clip_rect(text_clip);

    let title_y = if subtitle.is_empty() {
        rect.center().y
    } else {
        rect.center().y - 7.5
    };
    clipped.text(
        pos2(rect.left() + 42.0, title_y),
        egui::Align2::LEFT_CENTER,
        title,
        TextRole::LabelStrong.font(),
        fg,
    );

    if !subtitle.is_empty() {
        clipped.text(
            pos2(rect.left() + 42.0, rect.center().y + 8.5),
            egui::Align2::LEFT_CENTER,
            subtitle,
            TextRole::BodySmall.font(),
            palette.text_faint,
        );
    }

    if let Some(key) = shortcut {
        let galley = painter.layout_no_wrap(
            key.to_owned(),
            TextRole::MonoSmall.font(),
            palette.text_faint,
        );
        let chip_w = galley.size().x + 12.0;
        let chip_h = 20.0_f32;
        let chip_rect = Rect::from_min_size(
            pos2(
                rect.right() - chip_w - 10.0,
                chip_h.mul_add(-0.5, rect.center().y),
            ),
            vec2(chip_w, chip_h),
        );
        painter.rect(
            chip_rect,
            CornerRadius::same(5),
            palette.surface_sunken,
            Stroke::new(1.0_f32, palette.border),
            egui::StrokeKind::Inside,
        );
        painter.galley(
            pos2(
                galley.size().x.mul_add(-0.5, chip_rect.center().x),
                galley.size().y.mul_add(-0.5, chip_rect.center().y),
            ),
            galley,
            palette.text_faint,
        );
    }

    resp
}

/// Grouped setting row that stays two-column on wide windows and stacks cleanly
/// when narrow so controls never clip.
pub fn setting_row(
    ui: &mut Ui,
    palette: Palette,
    title: &str,
    description: &str,
    control: impl FnOnce(&mut Ui),
) {
    if ui.available_width() < 560.0 {
        ui.vertical(|ui| {
            ui.label(TextRole::LabelStrong.text(title).color(palette.text));
            ui.add(
                egui::Label::new(
                    TextRole::BodySmall
                        .text(description)
                        .color(palette.text_muted),
                )
                .wrap(),
            );
            ui.add_space(space::SM);
            ui.horizontal(control);
        });
    } else {
        ui.horizontal(|ui| {
            let max_label_w = (ui.available_width() * 0.54).max(200.0);
            ui.vertical(|ui| {
                ui.set_max_width(max_label_w);
                ui.label(TextRole::LabelStrong.text(title).color(palette.text));
                ui.add(
                    egui::Label::new(
                        TextRole::BodySmall
                            .text(description)
                            .color(palette.text_muted),
                    )
                    .wrap(),
                );
            });
            ui.with_layout(Layout::right_to_left(Align::Center), control);
        });
    }
}

/// Centered empty state with soft icon badge, clear explanation, and optional CTA.
pub fn empty_state(
    ui: &mut Ui,
    palette: Palette,
    icon: Icon,
    title: &str,
    body: &str,
    cta: impl FnOnce(&mut Ui),
) {
    card(ui, palette, |ui| {
        ui.vertical_centered(|ui| {
            ui.add_space(space::MD);
            let (rect, _) = ui.allocate_exact_size(Vec2::splat(48.0), Sense::hover());
            ui.painter()
                .rect_filled(rect, CornerRadius::same(radius::CARD), palette.primary_soft);
            icon.paint(ui.painter(), rect.center(), 24.0, palette.primary);
            ui.add_space(space::MD);
            ui.label(TextRole::Section.text(title).color(palette.text));
            ui.add_space(4.0);
            ui.add(
                egui::Label::new(TextRole::BodySmall.text(body).color(palette.text_muted)).wrap(),
            );
            ui.add_space(space::MD);
            cta(ui);
            ui.add_space(space::SM);
        });
    });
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
    copy_well_with_actions(ui, palette, label, display_value, copy_value, |_| {})
}

/// Sunken monospace well displaying a value with a built-in Copy button plus
/// additional right-aligned action buttons inside the well so nothing clips.
///
/// Returns `true` when the user clicks Copy.
pub fn copy_well_with_actions(
    ui: &mut Ui,
    palette: Palette,
    label: &str,
    display_value: &str,
    copy_value: &str,
    extra_actions: impl FnOnce(&mut Ui),
) -> bool {
    let mut copied = false;
    Frame::NONE
        .fill(palette.surface_sunken)
        .stroke(Stroke::new(1.0_f32, palette.border))
        .corner_radius(CornerRadius::same(radius::WELL))
        .inner_margin(Margin::symmetric(14, 10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            let narrow = ui.available_width() < 520.0;
            if narrow {
                ui.vertical(|ui| {
                    ui.add(
                        egui::Label::new(
                            TextRole::Caption
                                .text(label.to_ascii_uppercase())
                                .color(palette.text_faint),
                        )
                        .wrap(),
                    );
                    ui.add_space(3.0);
                    ui.add(
                        egui::Label::new(TextRole::Mono.text(display_value).color(palette.text))
                            .wrap(),
                    );
                    ui.add_space(space::SM);
                    ui.horizontal_wrapped(|ui| {
                        if secondary_button(ui, palette, "Copy").clicked() {
                            ui.ctx().copy_text(copy_value.to_owned());
                            copied = true;
                        }
                        extra_actions(ui);
                    });
                });
            } else {
                ui.horizontal(|ui| {
                    let left_max = (ui.available_width() - 210.0).max(160.0);
                    ui.vertical(|ui| {
                        ui.set_max_width(left_max);
                        ui.add(
                            egui::Label::new(
                                TextRole::Caption
                                    .text(label.to_ascii_uppercase())
                                    .color(palette.text_faint),
                            )
                            .wrap(),
                        );
                        ui.add_space(3.0);
                        ui.add(
                            egui::Label::new(
                                TextRole::Mono.text(display_value).color(palette.text),
                            )
                            .wrap(),
                        );
                    });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                            if secondary_button(ui, palette, "Copy").clicked() {
                                ui.ctx().copy_text(copy_value.to_owned());
                                copied = true;
                            }
                            extra_actions(ui);
                        });
                    });
                });
            }
        });
    copied
}

/// Renders a horizontal hairline divider.
pub fn divider(ui: &mut Ui, palette: Palette) {
    let rect = ui.available_rect_before_wrap();
    let (line_rect, _) = ui.allocate_exact_size(vec2(rect.width(), 1.0), Sense::hover());
    ui.painter()
        .rect_filled(line_rect, CornerRadius::ZERO, palette.border);
}

/// Compact pill button designed to sit cleanly on top of the brand gradient.
pub fn hero_ghost_button(ui: &mut Ui, label: &str) -> Response {
    let btn = Button::new(
        RichText::new(label)
            .font(TextRole::LabelStrong.font())
            .color(ON_GRADIENT),
    )
    .fill(Color32::from_rgba_unmultiplied(6, 17, 28, 72))
    .stroke(Stroke::new(1.0_f32, ON_GRADIENT.gamma_multiply(0.32)))
    .corner_radius(CornerRadius::same(radius::WELL))
    .min_size(vec2(0.0, 36.0));
    ui.add(btn).on_hover_cursor(CursorIcon::PointingHand)
}
