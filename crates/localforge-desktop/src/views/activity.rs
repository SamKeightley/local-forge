//! **Activity** screen: segmented outcome filters, live search, and a responsive
//! **Master-Detail Event Inspector** with 1-click File Revert.

use egui::{Align, CornerRadius, Frame, Layout, Margin, Stroke, Ui, vec2};
use localforge_core::{AuditEvent, AuditOutcome};
use localforge_server::BridgeSnapshot;
use localforge_ui::{
    Icon, Palette, TextRole, Tone, card, danger_button, divider, empty_state, page_header, radius,
    secondary_button, segmented_control, space, status_chip,
};

use super::audit_row;
use crate::app::{AuditFilter, LocalForgeApp};

/// Renders the **Activity** tab.
#[allow(clippy::too_many_lines)]
pub fn activity(
    app: &mut LocalForgeApp,
    ui: &mut Ui,
    ctx: &egui::Context,
    palette: Palette,
    snap: &BridgeSnapshot,
) {
    page_header(
        ui,
        palette,
        "Agent Activity",
        "Real-time audit log of every tool call, resource read, and OAuth event. Select any row to inspect or revert file mutations.",
    );
    ui.add_space(space::LG);

    if ui.available_width() < 560.0 {
        let _ = segmented_control(
            ui,
            palette,
            &mut app.audit_filter,
            &[
                (AuditFilter::All, "All"),
                (AuditFilter::Success, "Success"),
                (AuditFilter::Denied, "Denied"),
                (AuditFilter::Error, "Errors"),
            ],
        );
        ui.add_space(space::SM);
        ui.add(
            egui::TextEdit::singleline(&mut app.audit_search)
                .hint_text("Search tool, repo, or actor…")
                .desired_width(ui.available_width()),
        );
    } else {
        ui.horizontal(|ui| {
            let _ = segmented_control(
                ui,
                palette,
                &mut app.audit_filter,
                &[
                    (AuditFilter::All, "All"),
                    (AuditFilter::Success, "Success"),
                    (AuditFilter::Denied, "Denied"),
                    (AuditFilter::Error, "Errors"),
                ],
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut app.audit_search)
                        .hint_text("Search tool, repo, or actor…")
                        .desired_width(240.0),
                );
            });
        });
    }

    ui.add_space(space::MD);
    let needle = app.audit_search.trim().to_ascii_lowercase();
    let filtered: Vec<&AuditEvent> = snap
        .recent_audit
        .iter()
        .filter(|ev| app.audit_filter.matches(ev.outcome))
        .filter(|ev| {
            needle.is_empty()
                || ev.action.to_ascii_lowercase().contains(&needle)
                || ev.actor.to_ascii_lowercase().contains(&needle)
                || ev.summary.to_ascii_lowercase().contains(&needle)
                || ev
                    .repo
                    .as_deref()
                    .is_some_and(|r| r.to_ascii_lowercase().contains(&needle))
        })
        .collect();

    if filtered.is_empty() {
        empty_state(
            ui,
            palette,
            Icon::Activity,
            "No matching activity yet",
            "Connect an AI agent and ask it to inspect a repo or run tests to see live events stream here.",
            |_| {},
        );
        return;
    }

    let selected_event = app
        .selected_audit_id
        .as_deref()
        .and_then(|id| filtered.iter().find(|ev| ev.id.to_string() == id).copied())
        .or_else(|| filtered.first().copied());

    let selected_id_str = selected_event.map(|e| e.id.to_string());

    if ui.available_width() >= 740.0 {
        let total_w = ui.available_width();
        let gap = space::LG;
        let master_w = ((total_w - gap) * 0.57).floor();
        let detail_w = (total_w - gap - master_w).max(240.0);

        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            ui.allocate_ui_with_layout(vec2(master_w, 0.0), Layout::top_down(Align::LEFT), |ui| {
                ui.set_min_width(master_w);
                ui.set_max_width(master_w);
                for ev in &filtered {
                    let is_sel = selected_id_str.as_deref() == Some(ev.id.to_string().as_str());
                    if audit_row(ui, palette, ev, is_sel).clicked() {
                        app.selected_audit_id = Some(ev.id.to_string());
                    }
                    ui.add_space(6.0);
                }
            });

            ui.allocate_ui_with_layout(vec2(detail_w, 0.0), Layout::top_down(Align::LEFT), |ui| {
                ui.set_min_width(detail_w);
                ui.set_max_width(detail_w);
                if let Some(ev) = selected_event {
                    event_inspector_card(app, ui, ctx, palette, snap, ev);
                }
            });
        });
    } else {
        if let Some(ev) = selected_event {
            event_inspector_card(app, ui, ctx, palette, snap, ev);
            ui.add_space(space::MD);
        }
        for ev in &filtered {
            let is_sel = selected_id_str.as_deref() == Some(ev.id.to_string().as_str());
            if audit_row(ui, palette, ev, is_sel).clicked() {
                app.selected_audit_id = Some(ev.id.to_string());
            }
            ui.add_space(6.0);
        }
    }
}

#[allow(clippy::too_many_lines)]
fn event_inspector_card(
    app: &mut LocalForgeApp,
    ui: &mut Ui,
    ctx: &egui::Context,
    palette: Palette,
    snap: &BridgeSnapshot,
    ev: &AuditEvent,
) {
    let (tone, outcome_label) = match ev.outcome {
        AuditOutcome::Success => (Tone::Success, "SUCCESS"),
        AuditOutcome::Denied => (Tone::Warning, "DENIED"),
        AuditOutcome::Error => (Tone::Danger, "ERROR"),
    };

    card(ui, palette, |ui| {
        ui.horizontal(|ui| {
            ui.label(
                TextRole::Caption
                    .text("EVENT INSPECTOR")
                    .color(palette.text_faint),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                status_chip(ui, palette, outcome_label, tone);
            });
        });
        ui.add_space(6.0);
        ui.label(TextRole::Section.text(&ev.action).color(palette.text));
        ui.add_space(space::SM);
        divider(ui, palette);
        ui.add_space(space::SM);

        inspector_kv(ui, palette, "ACTOR", &ev.actor);
        inspector_kv(
            ui,
            palette,
            "REPOSITORY",
            ev.repo.as_deref().unwrap_or("— (global)"),
        );
        inspector_kv(
            ui,
            palette,
            "TIMESTAMP",
            &ev.timestamp.format("%Y-%m-%d %H:%M:%S UTC").to_string(),
        );
        inspector_kv(ui, palette, "LATENCY", &format!("{} ms", ev.duration_ms));
        inspector_kv(ui, palette, "EVENT ID", &ev.id.to_string());

        ui.add_space(space::SM);
        ui.label(
            TextRole::Caption
                .text("SUMMARY / PAYLOAD")
                .color(palette.text_faint),
        );
        ui.add_space(4.0);
        Frame::NONE
            .fill(palette.surface_sunken)
            .stroke(Stroke::new(1.0_f32, palette.border))
            .corner_radius(CornerRadius::same(radius::WELL))
            .inner_margin(Margin::same(12))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.add(
                    egui::Label::new(
                        TextRole::MonoSmall
                            .text(if ev.summary.is_empty() {
                                "(no summary payload)"
                            } else {
                                &ev.summary
                            })
                            .color(palette.text),
                    )
                    .wrap(),
                );
            });

        if let Some(revert_id) = ev.revert_id {
            let cp = snap.reverts.iter().find(|r| r.id == revert_id);
            ui.add_space(space::MD);
            divider(ui, palette);
            ui.add_space(space::SM);
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    TextRole::Caption
                        .text("1-CLICK FILE REVERT")
                        .color(palette.text_faint),
                );
                if let Some(summary) = cp {
                    if summary.reverted {
                        status_chip(ui, palette, "REVERTED", Tone::Neutral);
                    } else {
                        status_chip(ui, palette, &summary.relative_path, Tone::Primary);
                    }
                }
            });
            ui.add_space(6.0);
            let already_reverted = cp.is_some_and(|c| c.reverted);
            if !already_reverted && danger_button(ui, palette, "Revert File Change").clicked() {
                match app.controller.revert_mutation(revert_id) {
                    Ok(sum) => app.show_toast(
                        format!("Restored {} in '{}'", sum.relative_path, sum.repo),
                        Tone::Success,
                    ),
                    Err(err) => app.show_toast(format!("Revert failed: {err}"), Tone::Danger),
                }
            }
        }

        ui.add_space(space::MD);
        ui.horizontal_wrapped(|ui| {
            if secondary_button(ui, palette, "Copy Summary").clicked() {
                ctx.copy_text(ev.summary.clone());
                app.show_toast("Copied event summary", Tone::Success);
            }
            if secondary_button(ui, palette, "Copy Event ID").clicked() {
                ctx.copy_text(ev.id.to_string());
                app.show_toast("Copied event ID", Tone::Success);
            }
        });
    });
}

fn inspector_kv(ui: &mut Ui, palette: Palette, key: &str, value: &str) {
    ui.horizontal(|ui| {
        ui.label(TextRole::Caption.text(key).color(palette.text_faint));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.label(TextRole::MonoSmall.text(value).color(palette.text_muted));
        });
    });
    ui.add_space(4.0);
}
