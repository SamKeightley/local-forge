//! Reusable `egui` components built on HCI best practices for `LocalForge`.

use egui::{
    Align, Button, Color32, CornerRadius, Frame, Layout, Margin, Rect, Response, RichText, Sense,
    Stroke, Ui, Vec2, pos2, vec2,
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

/// Renders a standard rounded surface card spanning the full available width
/// with hairline border and generous padding.
pub fn card<R>(ui: &mut Ui, palette: Palette, add_contents: impl FnOnce(&mut Ui) -> R) -> R {
    Frame::NONE
        .fill(palette.surface)
        .stroke(Stroke::new(1.0_f32, palette.border))
        .corner_radius(CornerRadius::same(radius::CARD))
        .inner_margin(Margin::same(20))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add_contents(ui)
        })
        .inner
}

/// Renders a silky-smooth rounded brand-gradient hero card (`BRAND_TEAL` -> `BRAND_BLUE`)
/// tessellated as a true rounded-rectangle GPU triangle fan with zero corner artifacts.
pub fn hero_card<R>(ui: &mut Ui, add_contents: impl FnOnce(&mut Ui) -> R) -> R {
    let mut inner_out = None;
    let margin = 24_i8;
    let frame_resp = Frame::NONE
        .corner_radius(CornerRadius::same(radius::SHEET))
        .inner_margin(Margin::same(margin))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            let layer_idx = ui.painter().add(egui::Shape::Noop);
            ui.visuals_mut().override_text_color = Some(ON_GRADIENT);
            let val = add_contents(ui);
            inner_out = Some(val);
            layer_idx
        });

    let full_rect = frame_resp.response.rect;
    let shapes = build_rounded_gradient_shapes(full_rect, radius::SHEET);
    ui.painter().set(frame_resp.inner, egui::Shape::Vec(shapes));

    // Safe because the closure always runs exactly once.
    inner_out.unwrap_or_else(|| unreachable_placeholder())
}

#[allow(clippy::panic)]
fn unreachable_placeholder<R>() -> R {
    // Frame::show always invokes its closure once; this branch is statically unreachable.
    loop {
        std::hint::spin_loop();
    }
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

    // Exact mathematical rounded-rectangle perimeter (16 smooth arc segments per corner).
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

    vec![
        egui::Shape::mesh(mesh),
        egui::Shape::rect_stroke(
            rect,
            CornerRadius::same(corner_r),
            Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 42)),
            egui::StrokeKind::Inside,
        ),
    ]
}

fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let mix =
        |x: u8, y: u8| -> u8 { f32::from(x).mul_add(1.0 - t, f32::from(y) * t).round() as u8 };
    Color32::from_rgb(mix(a.r(), b.r()), mix(a.g(), b.g()), mix(a.b(), b.b()))
}

/// Renders a live semantic status indicator dot with a soft outer halo ring.
pub fn status_dot(ui: &mut Ui, palette: Palette, tone: Tone, label: &str) {
    let (fg, _) = tone.colors(palette);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 7.0;
        let (rect, _) = ui.allocate_exact_size(vec2(12.0, 12.0), Sense::hover());
        ui.painter()
            .circle_filled(rect.center(), 6.0, fg.gamma_multiply(0.25));
        ui.painter().circle_filled(rect.center(), 3.6, fg);
        ui.label(TextRole::Caption.text(label).color(fg));
    });
}

/// Renders a compact semantic pill chip.
pub fn status_chip(ui: &mut Ui, palette: Palette, text: &str, tone: Tone) {
    let (fg, bg) = tone.colors(palette);
    Frame::NONE
        .fill(bg)
        .stroke(Stroke::new(1.0_f32, fg.gamma_multiply(0.4)))
        .corner_radius(CornerRadius::same(radius::PILL))
        .inner_margin(Margin::symmetric(9, 3))
        .show(ui, |ui| {
            ui.label(TextRole::Caption.text(text).color(fg));
        });
}

/// Renders a full-width KPI stat tile with an icon badge tile and crisp stat value.
pub fn stat_tile(ui: &mut Ui, palette: Palette, label: &str, value: &str, icon: Icon, tone: Tone) {
    let (fg, soft) = tone.colors(palette);
    Frame::NONE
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
                    ui.painter().rect_filled(rect, CornerRadius::same(10), soft);
                    icon.paint(ui.painter(), rect.center(), 17.0, fg);
                });
            });
        });
}

/// Smooth animated macOS/iOS-style pill toggle switch.
pub fn toggle_switch(ui: &mut Ui, palette: Palette, on: &mut bool) -> Response {
    let desired = vec2(40.0, 22.0);
    let (rect, mut response) = ui.allocate_exact_size(desired, Sense::click());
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
    let border = if *on {
        palette.primary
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

/// Inline segmented control allowing 1-click switching between mutually exclusive options.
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
                        .corner_radius(CornerRadius::same(6))
                        .min_size(vec2(0.0, 26.0));
                    if ui.add(btn).clicked() && !active {
                        *current = value;
                        changed = true;
                    }
                }
            });
        });
    changed
}

/// Primary filled action button.
pub fn primary_button(ui: &mut Ui, palette: Palette, label: &str) -> Response {
    let btn = Button::new(TextRole::LabelStrong.text(label).color(palette.on_primary))
        .fill(palette.primary)
        .stroke(Stroke::NONE)
        .corner_radius(CornerRadius::same(radius::CONTROL))
        .min_size(vec2(0.0, 34.0));
    ui.add(btn)
}

/// Secondary outlined button.
pub fn secondary_button(ui: &mut Ui, palette: Palette, label: &str) -> Response {
    let btn = Button::new(TextRole::BodySmall.text(label).color(palette.text))
        .fill(palette.surface_raised)
        .stroke(Stroke::new(1.0_f32, palette.border))
        .corner_radius(CornerRadius::same(radius::CONTROL))
        .min_size(vec2(0.0, 34.0));
    ui.add(btn)
}

/// Destructive / danger button (revoke, remove, deny, stop).
pub fn danger_button(ui: &mut Ui, palette: Palette, label: &str) -> Response {
    let btn = Button::new(TextRole::LabelStrong.text(label).color(palette.danger))
        .fill(palette.danger_soft)
        .stroke(Stroke::new(1.0_f32, palette.danger.gamma_multiply(0.45)))
        .corner_radius(CornerRadius::same(radius::CONTROL))
        .min_size(vec2(0.0, 34.0));
    ui.add(btn)
}

/// Architectural sidebar navigation row painted directly so the entire button
/// surface (including icon, text, and badge) is 100% clickable with zero dead zones.
pub fn nav_item(
    ui: &mut Ui,
    palette: Palette,
    icon: Icon,
    label: &str,
    badge: Option<(usize, Tone)>,
    selected: bool,
) -> Response {
    let desired = vec2(ui.available_width(), 38.0);
    let (rect, response) = ui.allocate_exact_size(desired, Sense::click());
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);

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

    if selected {
        let rail = Rect::from_min_size(
            pos2(rect.left() + 2.0, rect.top() + 8.0),
            vec2(3.0, rect.height() - 16.0),
        );
        painter.rect_filled(rail, CornerRadius::same(2), palette.primary);
    }

    // Paint vector icon directly (no child widget stealing pointer events).
    let icon_center = pos2(rect.left() + 22.0, rect.center().y);
    icon.paint(painter, icon_center, 16.0, icon_color);

    // Paint label directly.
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

    // Paint compact right-aligned pill badge directly.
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
    }

    response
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
            let max_label_w = (ui.available_width() * 0.56).max(200.0);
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
                .rect_filled(rect, CornerRadius::same(14), palette.primary_soft);
            icon.paint(ui.painter(), rect.center(), 24.0, palette.primary);
            ui.add_space(space::MD);
            ui.label(TextRole::Section.text(title).color(palette.text));
            ui.add_space(4.0);
            ui.label(TextRole::BodySmall.text(body).color(palette.text_muted));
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
        .corner_radius(CornerRadius::same(radius::CONTROL))
        .inner_margin(Margin::symmetric(14, 10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            let narrow = ui.available_width() < 460.0;
            if narrow {
                ui.vertical(|ui| {
                    ui.label(
                        TextRole::Caption
                            .text(label.to_ascii_uppercase())
                            .color(palette.text_faint),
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
                    ui.vertical(|ui| {
                        ui.label(
                            TextRole::Caption
                                .text(label.to_ascii_uppercase())
                                .color(palette.text_faint),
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
                        extra_actions(ui);
                        if secondary_button(ui, palette, "Copy").clicked() {
                            ui.ctx().copy_text(copy_value.to_owned());
                            copied = true;
                        }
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
    .fill(Color32::from_rgba_unmultiplied(0, 0, 0, 56))
    .stroke(Stroke::new(1.0_f32, ON_GRADIENT.gamma_multiply(0.35)))
    .corner_radius(CornerRadius::same(10))
    .min_size(vec2(0.0, 36.0));
    ui.add(btn)
}
