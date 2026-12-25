//! Crisp pure-vector icons painted directly via [`egui::Painter`].
//!
//! Avoids missing OS emoji glyphs and ensures razor-sharp rendering at every
//! DPI scaling factor on Windows, macOS, and Linux.

#![allow(clippy::suboptimal_flops, clippy::cast_precision_loss)]

use egui::{Color32, CornerRadius, Painter, Pos2, Rect, Stroke, Vec2, pos2};

/// Semantic vector icon identifiers used across navigation, cards, and buttons.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    /// Grid / dashboard overview icon.
    Overview,
    /// Shield / security approval icon.
    Shield,
    /// Folder / repository icon.
    Folder,
    /// Pulse / live activity icon.
    Activity,
    /// Link / connected clients icon.
    Link,
    /// Sliders / settings icon.
    Settings,
    /// Sun icon (switch to light theme).
    Sun,
    /// Crescent moon icon (switch to dark theme).
    Moon,
    /// Checkmark icon.
    Check,
    /// Sparkle / AI agent icon.
    Sparkle,
    /// Wrench / MCP tools icon.
    Tools,
    /// Plus / add icon.
    Plus,
    /// Refresh / rotate icon.
    Refresh,
    /// Magnifying glass search icon.
    Search,
    /// Command / keyboard action icon.
    Command,
    /// Overlapping pages copy icon.
    Copy,
    /// External link arrow icon.
    ExternalLink,
    /// Right chevron disclosure icon.
    ChevronRight,
    /// Close `X` icon.
    Close,
    /// Warning triangle icon.
    AlertTriangle,
}

impl Icon {
    /// Paints this icon centered at `center` inside a `size × size` logical box.
    #[allow(clippy::too_many_lines)]
    pub fn paint(self, painter: &Painter, center: Pos2, size: f32, color: Color32) {
        let s = size * 0.5;
        let stroke = Stroke::new((size * 0.1).clamp(1.3_f32, 2.0_f32), color);

        match self {
            Self::Overview => {
                let gap = size * 0.08;
                let cell = (size * 0.82 - gap) * 0.5;
                let x0 = center.x - cell - gap * 0.5;
                let y0 = center.y - cell - gap * 0.5;
                let r = CornerRadius::same(2);
                for (dx, dy) in [
                    (0.0, 0.0),
                    (cell + gap, 0.0),
                    (0.0, cell + gap),
                    (cell + gap, cell + gap),
                ] {
                    let rect = Rect::from_min_size(pos2(x0 + dx, y0 + dy), Vec2::splat(cell));
                    painter.rect_stroke(rect, r, stroke, egui::StrokeKind::Inside);
                }
            }
            Self::Shield => {
                let pts = vec![
                    pos2(center.x, center.y - s * 0.82),
                    pos2(center.x + s * 0.72, center.y - s * 0.45),
                    pos2(center.x + s * 0.62, center.y + s * 0.25),
                    pos2(center.x, center.y + s * 0.85),
                    pos2(center.x - s * 0.62, center.y + s * 0.25),
                    pos2(center.x - s * 0.72, center.y - s * 0.45),
                ];
                painter.add(egui::Shape::closed_line(pts, stroke));
            }
            Self::Folder => {
                let pts = vec![
                    pos2(center.x - s * 0.8, center.y - s * 0.55),
                    pos2(center.x - s * 0.15, center.y - s * 0.55),
                    pos2(center.x + s * 0.05, center.y - s * 0.30),
                    pos2(center.x + s * 0.8, center.y - s * 0.30),
                    pos2(center.x + s * 0.8, center.y + s * 0.62),
                    pos2(center.x - s * 0.8, center.y + s * 0.62),
                ];
                painter.add(egui::Shape::closed_line(pts, stroke));
            }
            Self::Activity => {
                let pts = vec![
                    pos2(center.x - s * 0.85, center.y + s * 0.05),
                    pos2(center.x - s * 0.42, center.y + s * 0.05),
                    pos2(center.x - s * 0.18, center.y - s * 0.68),
                    pos2(center.x + s * 0.18, center.y + s * 0.68),
                    pos2(center.x + s * 0.44, center.y - s * 0.15),
                    pos2(center.x + s * 0.85, center.y - s * 0.15),
                ];
                painter.add(egui::Shape::line(pts, stroke));
            }
            Self::Link => {
                let r1 = Rect::from_center_size(
                    pos2(center.x - s * 0.28, center.y + s * 0.15),
                    Vec2::new(s * 0.9, s * 0.52),
                );
                let r2 = Rect::from_center_size(
                    pos2(center.x + s * 0.28, center.y - s * 0.15),
                    Vec2::new(s * 0.9, s * 0.52),
                );
                painter.rect_stroke(r1, CornerRadius::same(4), stroke, egui::StrokeKind::Inside);
                painter.rect_stroke(r2, CornerRadius::same(4), stroke, egui::StrokeKind::Inside);
            }
            Self::Settings => {
                for (row, knob_x) in [(-0.48_f32, -0.25_f32), (0.0, 0.3), (0.48, -0.1)] {
                    let y = center.y + s * row;
                    painter.line_segment(
                        [pos2(center.x - s * 0.8, y), pos2(center.x + s * 0.8, y)],
                        stroke,
                    );
                    painter.circle_filled(pos2(center.x + s * knob_x, y), s * 0.2, color);
                }
            }
            Self::Sun => {
                painter.circle_stroke(center, s * 0.36, stroke);
                for i in 0..8 {
                    let angle = (i as f32) * std::f32::consts::FRAC_PI_4;
                    let dir = Vec2::new(angle.cos(), angle.sin());
                    painter.line_segment(
                        [center + dir * (s * 0.58), center + dir * (s * 0.86)],
                        stroke,
                    );
                }
            }
            Self::Moon => {
                painter.circle_stroke(center, s * 0.65, stroke);
                painter.circle_filled(
                    pos2(center.x + s * 0.22, center.y - s * 0.18),
                    s * 0.22,
                    color,
                );
            }
            Self::Check => {
                let pts = vec![
                    pos2(center.x - s * 0.65, center.y + s * 0.05),
                    pos2(center.x - s * 0.15, center.y + s * 0.55),
                    pos2(center.x + s * 0.7, center.y - s * 0.5),
                ];
                painter.add(egui::Shape::line(pts, stroke));
            }
            Self::Sparkle => {
                let pts = vec![
                    pos2(center.x, center.y - s * 0.85),
                    pos2(center.x + s * 0.22, center.y - s * 0.22),
                    pos2(center.x + s * 0.85, center.y),
                    pos2(center.x + s * 0.22, center.y + s * 0.22),
                    pos2(center.x, center.y + s * 0.85),
                    pos2(center.x - s * 0.22, center.y + s * 0.22),
                    pos2(center.x - s * 0.85, center.y),
                    pos2(center.x - s * 0.22, center.y - s * 0.22),
                ];
                painter.add(egui::Shape::closed_line(pts, stroke));
            }
            Self::Tools => {
                painter.line_segment(
                    [
                        pos2(center.x - s * 0.65, center.y + s * 0.65),
                        pos2(center.x + s * 0.45, center.y - s * 0.45),
                    ],
                    stroke,
                );
                painter.circle_stroke(
                    pos2(center.x + s * 0.42, center.y - s * 0.42),
                    s * 0.34,
                    stroke,
                );
            }
            Self::Plus => {
                painter.line_segment(
                    [
                        pos2(center.x - s * 0.65, center.y),
                        pos2(center.x + s * 0.65, center.y),
                    ],
                    stroke,
                );
                painter.line_segment(
                    [
                        pos2(center.x, center.y - s * 0.65),
                        pos2(center.x, center.y + s * 0.65),
                    ],
                    stroke,
                );
            }
            Self::Refresh => {
                let mut pts = Vec::with_capacity(14);
                for i in 0..13 {
                    let t = (i as f32) / 12.0;
                    let a = -0.5 + t * 5.0;
                    pts.push(pos2(
                        center.x + a.cos() * s * 0.62,
                        center.y + a.sin() * s * 0.62,
                    ));
                }
                painter.add(egui::Shape::line(pts, stroke));
            }
            Self::Search => {
                let lens = pos2(center.x - s * 0.14, center.y - s * 0.14);
                painter.circle_stroke(lens, s * 0.48, stroke);
                painter.line_segment(
                    [
                        pos2(center.x + s * 0.22, center.y + s * 0.22),
                        pos2(center.x + s * 0.72, center.y + s * 0.72),
                    ],
                    stroke,
                );
            }
            Self::Command => {
                let inner = Rect::from_center_size(center, Vec2::splat(s * 0.68));
                painter.rect_stroke(inner, CornerRadius::ZERO, stroke, egui::StrokeKind::Inside);
                for (dx, dy) in [(-0.52, -0.52), (0.52, -0.52), (0.52, 0.52), (-0.52, 0.52)] {
                    painter.circle_stroke(
                        pos2(center.x + s * dx, center.y + s * dy),
                        s * 0.22,
                        stroke,
                    );
                }
            }
            Self::Copy => {
                let front = Rect::from_center_size(
                    pos2(center.x + s * 0.16, center.y + s * 0.16),
                    Vec2::new(s * 0.88, s * 1.05),
                );
                let back = Rect::from_center_size(
                    pos2(center.x - s * 0.18, center.y - s * 0.18),
                    Vec2::new(s * 0.88, s * 1.05),
                );
                painter.rect_stroke(
                    back,
                    CornerRadius::same(2),
                    Stroke::new(stroke.width, color.gamma_multiply(0.55)),
                    egui::StrokeKind::Inside,
                );
                painter.rect_stroke(
                    front,
                    CornerRadius::same(2),
                    stroke,
                    egui::StrokeKind::Inside,
                );
            }
            Self::ExternalLink => {
                let box_pts = vec![
                    pos2(center.x - s * 0.08, center.y - s * 0.62),
                    pos2(center.x - s * 0.68, center.y - s * 0.62),
                    pos2(center.x - s * 0.68, center.y + s * 0.68),
                    pos2(center.x + s * 0.62, center.y + s * 0.68),
                    pos2(center.x + s * 0.62, center.y + s * 0.08),
                ];
                painter.add(egui::Shape::line(box_pts, stroke));
                painter.line_segment(
                    [
                        pos2(center.x - s * 0.05, center.y + s * 0.05),
                        pos2(center.x + s * 0.72, center.y - s * 0.72),
                    ],
                    stroke,
                );
                let head = vec![
                    pos2(center.x + s * 0.22, center.y - s * 0.72),
                    pos2(center.x + s * 0.72, center.y - s * 0.72),
                    pos2(center.x + s * 0.72, center.y - s * 0.22),
                ];
                painter.add(egui::Shape::line(head, stroke));
            }
            Self::ChevronRight => {
                let pts = vec![
                    pos2(center.x - s * 0.28, center.y - s * 0.58),
                    pos2(center.x + s * 0.34, center.y),
                    pos2(center.x - s * 0.28, center.y + s * 0.58),
                ];
                painter.add(egui::Shape::line(pts, stroke));
            }
            Self::Close => {
                painter.line_segment(
                    [
                        pos2(center.x - s * 0.55, center.y - s * 0.55),
                        pos2(center.x + s * 0.55, center.y + s * 0.55),
                    ],
                    stroke,
                );
                painter.line_segment(
                    [
                        pos2(center.x + s * 0.55, center.y - s * 0.55),
                        pos2(center.x - s * 0.55, center.y + s * 0.55),
                    ],
                    stroke,
                );
            }
            Self::AlertTriangle => {
                let pts = vec![
                    pos2(center.x, center.y - s * 0.76),
                    pos2(center.x + s * 0.80, center.y + s * 0.68),
                    pos2(center.x - s * 0.80, center.y + s * 0.68),
                ];
                painter.add(egui::Shape::closed_line(pts, stroke));
                painter.line_segment(
                    [
                        pos2(center.x, center.y - s * 0.22),
                        pos2(center.x, center.y + s * 0.18),
                    ],
                    stroke,
                );
                painter.circle_filled(pos2(center.x, center.y + s * 0.42), s * 0.11, color);
            }
        }
    }
}
