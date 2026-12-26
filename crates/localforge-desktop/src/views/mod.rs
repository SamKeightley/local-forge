//! Playbook-engineered desktop screens split into cohesive per-view modules:
//! - [`overview()`] — Adaptive setup rail, true-curved Hero banner, Bento KPIs, Quick Connect
//! - [`approvals()`] — Unified diff previews, 15-minute session grants, and denial notes
//! - [`repositories()`] — Sandboxed folders, segmented tiers, and 1-click Git Worktree isolation
//! - [`activity()`] — Searchable Master-Detail Event Inspector with 1-click File Revert
//! - [`clients()`] — Persistent OAuth 2.1 clients and active MCP sessions
//! - [`settings()`] — Tunnel provider, ports, and Toolchain Doctor

mod activity;
mod approvals;
mod clients;
mod overview;
mod repositories;
mod settings;

use std::path::Path;

use egui::{
    CornerRadius, CursorIcon, Frame, Margin, Rect, Response, Sense, Stroke, Ui, pos2, vec2,
};
use localforge_core::{AuditEvent, AuditOutcome};
use localforge_ui::{Palette, TextRole, Tone, radius};

pub use activity::activity;
pub use approvals::approvals;
pub use clients::clients;
pub use overview::overview;
pub use repositories::repositories;
pub use settings::settings;

/// Semantic inline alert banner shared across screens.
fn alert_banner(ui: &mut Ui, palette: Palette, message: &str, tone: Tone) {
    let (fg, bg) = tone.colors(palette);
    Frame::NONE
        .fill(bg)
        .stroke(Stroke::new(1.0_f32, fg.gamma_multiply(0.5)))
        .corner_radius(CornerRadius::same(radius::WELL))
        .inner_margin(Margin::symmetric(14, 10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.add(egui::Label::new(TextRole::BodySmall.text(message).color(fg)).wrap());
        });
}

/// Full-surface painter-rendered audit row so hovering text never blocks selection clicks.
#[allow(clippy::too_many_lines)]
fn audit_row(ui: &mut Ui, palette: Palette, ev: &AuditEvent, selected: bool) -> Response {
    let (tone, label) = match ev.outcome {
        AuditOutcome::Success => (Tone::Success, "OK"),
        AuditOutcome::Denied => (Tone::Warning, "DENIED"),
        AuditOutcome::Error => (Tone::Danger, "ERROR"),
    };
    let (accent, soft) = tone.colors(palette);

    let has_summary = !ev.summary.is_empty();
    let row_h = if has_summary { 56.0 } else { 38.0 };
    let desired = vec2(ui.available_width(), row_h);
    let (rect, resp) = ui.allocate_exact_size(desired, Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);

    let fill = if selected {
        palette.primary_soft
    } else if resp.hovered() {
        palette.surface_raised
    } else {
        palette.surface
    };
    let border = if resp.has_focus() {
        palette.primary
    } else if selected {
        palette.primary.gamma_multiply(0.65)
    } else {
        palette.border
    };

    let painter = ui.painter();
    painter.rect(
        rect,
        CornerRadius::same(radius::WELL),
        fill,
        Stroke::new(1.0_f32, border),
        egui::StrokeKind::Inside,
    );

    // 3px semantic left rail
    let rail = Rect::from_min_size(
        pos2(rect.left() + 1.0, rect.top() + 7.0),
        vec2(3.0, (rect.height() - 14.0).max(4.0)),
    );
    painter.rect_filled(rail, CornerRadius::same(2), accent);

    // Right-aligned outcome + latency pill
    let chip_text = format!("{label} · {}ms", ev.duration_ms);
    let chip_galley = painter.layout_no_wrap(chip_text, TextRole::Caption.font(), accent);
    let chip_w = chip_galley.size().x + 16.0;
    let chip_h = 20.0_f32;
    let top_y = if has_summary {
        rect.top() + 18.0
    } else {
        rect.center().y
    };
    let chip_rect = Rect::from_min_size(
        pos2(rect.right() - chip_w - 12.0, chip_h.mul_add(-0.5, top_y)),
        vec2(chip_w, chip_h),
    );
    painter.rect(
        chip_rect,
        CornerRadius::same(radius::PILL),
        soft,
        Stroke::new(1.0_f32, accent.gamma_multiply(0.4)),
        egui::StrokeKind::Inside,
    );
    painter.galley(
        pos2(
            chip_galley.size().x.mul_add(-0.5, chip_rect.center().x),
            chip_galley.size().y.mul_add(-0.5, chip_rect.center().y),
        ),
        chip_galley,
        accent,
    );

    // Timestamp + actor caption to the left of the pill
    let meta = format!("{} · {}", ev.actor, ev.timestamp.format("%H:%M:%S"));
    let meta_galley = painter.layout_no_wrap(meta, TextRole::Caption.font(), palette.text_faint);
    let show_meta = rect.width() > 430.0;
    let heading_right = if show_meta {
        let meta_left = chip_rect.left() - meta_galley.size().x - 10.0;
        painter.galley(
            pos2(meta_left, meta_galley.size().y.mul_add(-0.5, top_y)),
            meta_galley,
            palette.text_faint,
        );
        (meta_left - 8.0).max(rect.left() + 24.0)
    } else {
        (chip_rect.left() - 8.0).max(rect.left() + 24.0)
    };

    // Left action + repo title clipped cleanly so it never paints over status chips
    let base_heading = ev
        .repo
        .as_deref()
        .map_or_else(|| ev.action.clone(), |r| format!("{}  [{}]", ev.action, r));
    let heading = if ev.revert_id.is_some() {
        format!("{base_heading}  ·  undoable")
    } else {
        base_heading
    };
    let heading_clip = Rect::from_min_max(
        pos2(rect.left() + 14.0, rect.top()),
        pos2(heading_right, rect.bottom()),
    );
    painter.with_clip_rect(heading_clip).text(
        pos2(rect.left() + 16.0, top_y),
        egui::Align2::LEFT_CENTER,
        heading,
        TextRole::Mono.font(),
        palette.text,
    );

    // Single-line clipped summary preview on second line
    if has_summary {
        let max_chars = ((rect.width() - 32.0) / 7.2).max(20.0);
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let limit = max_chars as usize;
        let preview = truncate_chars(&ev.summary, limit);
        painter.text(
            pos2(rect.left() + 16.0, rect.top() + 38.0),
            egui::Align2::LEFT_CENTER,
            preview,
            TextRole::MonoSmall.font(),
            palette.text_muted,
        );
    }

    resp
}

fn truncate_chars(text: &str, max_chars: usize) -> String {
    let single_line = text.replace(['\r', '\n'], " ");
    let mut chars = single_line.chars();
    let truncated: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{truncated}…")
    } else {
        truncated
    }
}

fn clean_display_path(path: &Path) -> String {
    let raw = path.display().to_string();
    raw.strip_prefix(r"\\?\").unwrap_or(&raw).to_owned()
}

fn derive_alias(path: &Path) -> String {
    let raw = path
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "repo".to_owned());
    let cleaned: String = raw
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.') {
                c
            } else {
                '-'
            }
        })
        .collect();
    let trimmed = cleaned.trim_start_matches('.').trim_matches('-');
    let bounded: String = trimmed.chars().take(64).collect();
    if bounded.is_empty() {
        "repo".to_owned()
    } else {
        bounded
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn derive_alias_matches_core_repo_name_rules() {
        assert_eq!(derive_alias(Path::new("/home/user/.dotfiles")), "dotfiles");
        assert_eq!(derive_alias(Path::new("...---")), "repo");
        let long = "a".repeat(90);
        let alias = derive_alias(Path::new(&long));
        assert_eq!(alias.len(), 64);
        assert!(localforge_core::registry::validate_repo_name(&alias).is_ok());
    }
}
