//! **Approvals** screen: live human-in-the-loop mutation review with syntax-colored
//! unified diff previews, 15-minute scoped session grants, and owner denial feedback notes.

use egui::{Align, CornerRadius, Frame, Layout, Margin, Stroke, Ui};
use localforge_core::ApprovalDecision;
use localforge_server::BridgeSnapshot;
use localforge_ui::{
    Icon, Palette, TextRole, Tone, card, danger_button, empty_state, page_header, primary_button,
    radius, secondary_button, section_header, space, status_chip,
};

use crate::app::{LocalForgeApp, NavTab};

/// Renders the **Approvals** tab.
#[allow(clippy::too_many_lines)]
pub fn approvals(app: &mut LocalForgeApp, ui: &mut Ui, palette: Palette, snap: &BridgeSnapshot) {
    page_header(
        ui,
        palette,
        "Pending Agent Approvals",
        "Inspect pre-execution file diffs or commands, grant 15-minute tool windows, or deny with guidance back to the agent.",
    );
    ui.add_space(space::LG);

    if snap.pending_approvals.is_empty() && snap.active_grants.is_empty() {
        empty_state(
            ui,
            palette,
            Icon::Shield,
            "No pending approvals",
            "Turn on 'Approve Writes' on any repository to review file diffs, commands, and pushes here before they run.",
            |ui| {
                if secondary_button(ui, palette, "Manage Repositories").clicked() {
                    app.tab = NavTab::Repositories;
                }
            },
        );
        return;
    }

    for item in &snap.pending_approvals {
        let key = item.id.to_string();
        card(ui, palette, |ui| {
            ui.horizontal_wrapped(|ui| {
                status_chip(ui, palette, &item.tool, Tone::Warning);
                status_chip(ui, palette, &item.repo, Tone::Primary);
                ui.label(
                    TextRole::BodySmall
                        .text(format!(
                            "{} · {}",
                            item.actor,
                            item.created_at.format("%H:%M:%S UTC")
                        ))
                        .color(palette.text_muted),
                );
            });
            ui.add_space(space::SM);
            Frame::NONE
                .fill(palette.surface_sunken)
                .stroke(Stroke::new(1.0_f32, palette.border))
                .corner_radius(CornerRadius::same(radius::WELL))
                .inner_margin(Margin::symmetric(12, 9))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.add(
                        egui::Label::new(
                            TextRole::MonoSmall
                                .text(if item.summary.is_empty() {
                                    "(no arguments)"
                                } else {
                                    &item.summary
                                })
                                .color(palette.text),
                        )
                        .wrap(),
                    );
                });

            if let Some(diff) = &item.preview_diff {
                ui.add_space(space::SM);
                ui.label(
                    TextRole::Caption
                        .text("PRE-EXECUTION PREVIEW")
                        .color(palette.text_faint),
                );
                ui.add_space(4.0);
                render_diff_preview(ui, palette, &key, diff);
            }

            ui.add_space(space::SM);
            let mut decision_chosen: Option<ApprovalDecision> = None;
            {
                let note_buf = app.approval_notes.entry(key.clone()).or_default();
                ui.add(
                    egui::TextEdit::singleline(note_buf)
                        .hint_text("Optional feedback note to agent (returned on denial)…")
                        .desired_width(ui.available_width()),
                );
            }

            ui.add_space(space::MD);
            ui.horizontal_wrapped(|ui| {
                if primary_button(ui, palette, "Approve Once").clicked() {
                    decision_chosen = Some(ApprovalDecision::Approve);
                }
                if secondary_button(ui, palette, "Allow 15m").clicked() {
                    decision_chosen = Some(ApprovalDecision::ApproveSession);
                }
                if danger_button(ui, palette, "Deny").clicked() {
                    decision_chosen = Some(ApprovalDecision::Deny);
                }
            });

            if let Some(decision) = decision_chosen {
                let note = app
                    .approval_notes
                    .remove(&key)
                    .map(|s| s.trim().to_owned())
                    .filter(|s| !s.is_empty());
                if app
                    .controller
                    .resolve_approval_with_note(item.id, decision, note)
                {
                    let (msg, tone) = match decision {
                        ApprovalDecision::Approve => {
                            (format!("Approved {}", item.tool), Tone::Success)
                        }
                        ApprovalDecision::ApproveSession => (
                            format!("Allowed {} on '{}' for 15 minutes", item.tool, item.repo),
                            Tone::Success,
                        ),
                        ApprovalDecision::Deny => (format!("Denied {}", item.tool), Tone::Danger),
                    };
                    app.show_toast(msg, tone);
                } else {
                    app.show_toast("Approval already resolved or expired", Tone::Warning);
                }
            }
        });
        ui.add_space(space::SM);
    }

    if !snap.active_grants.is_empty() {
        ui.add_space(space::MD);
        card(ui, palette, |ui| {
            section_header(
                ui,
                palette,
                "Active 15-Minute Session Grants",
                Some("Scoped (actor, repository, tool) permissions currently auto-approving."),
            );
            ui.add_space(space::MD);
            for grant in &snap.active_grants {
                Frame::NONE
                    .fill(palette.surface_sunken)
                    .stroke(Stroke::new(1.0_f32, palette.border))
                    .corner_radius(CornerRadius::same(radius::WELL))
                    .inner_margin(Margin::symmetric(14, 10))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            ui.vertical(|ui| {
                                ui.horizontal_wrapped(|ui| {
                                    status_chip(ui, palette, &grant.tool, Tone::Success);
                                    status_chip(ui, palette, &grant.repo, Tone::Primary);
                                });
                                ui.add_space(3.0);
                                ui.label(
                                    TextRole::MonoSmall
                                        .text(format!(
                                            "{} · expires {}",
                                            grant.actor,
                                            grant.expires_at.format("%H:%M:%S UTC")
                                        ))
                                        .color(palette.text_muted),
                                );
                            });
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if danger_button(ui, palette, "Revoke Grant").clicked()
                                    && app.controller.revoke_approval_grant(grant.id)
                                {
                                    app.show_toast(
                                        format!("Revoked 15m grant for {}", grant.tool),
                                        Tone::Warning,
                                    );
                                }
                            });
                        });
                    });
                ui.add_space(6.0);
            }
        });
    }
}

fn render_diff_preview(ui: &mut Ui, palette: Palette, salt: &str, diff: &str) {
    Frame::NONE
        .fill(palette.surface_sunken)
        .stroke(Stroke::new(1.0_f32, palette.border))
        .corner_radius(CornerRadius::same(radius::WELL))
        .inner_margin(Margin::same(12))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            egui::ScrollArea::both()
                .id_salt(("approval_diff", salt))
                .max_height(210.0)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    for line in diff.lines() {
                        let color = if line.starts_with("+++") || line.starts_with("---") {
                            palette.text_faint
                        } else if line.starts_with('+') {
                            palette.success
                        } else if line.starts_with('-') {
                            palette.danger
                        } else if line.starts_with("@@") || line.starts_with("$ ") {
                            palette.primary
                        } else {
                            palette.text_muted
                        };
                        ui.label(TextRole::MonoSmall.text(line).color(color));
                    }
                });
        });
}
