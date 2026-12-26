//! **Clients & Auth** screen: inspect and revoke persistent OAuth 2.1 clients
//! and live MCP protocol sessions.

use egui::{Align, CornerRadius, Frame, Layout, Margin, Stroke, Ui};
use localforge_server::BridgeSnapshot;
use localforge_ui::{
    Palette, TextRole, Tone, card, danger_button, page_header, radius, secondary_button,
    section_header, space,
};

use crate::app::LocalForgeApp;

/// Renders the **Clients & Auth** tab.
#[allow(clippy::too_many_lines)]
pub fn clients(app: &mut LocalForgeApp, ui: &mut Ui, palette: Palette, snap: &BridgeSnapshot) {
    page_header(
        ui,
        palette,
        "Clients & Authorization",
        "View and immediately revoke connected cloud AI clients or active MCP sessions. OAuth registrations and SHA-256 token hashes persist across restarts.",
    );
    ui.add_space(space::LG);

    card(ui, palette, |ui| {
        section_header(
            ui,
            palette,
            "Authorized OAuth 2.1 Clients",
            Some("Cloud connectors paired with your LocalForge instance."),
        );
        ui.add_space(space::MD);
        if snap.oauth_clients.is_empty() {
            ui.label(
                TextRole::BodySmall
                    .text("No OAuth clients authorized yet. Use 'Connect to Gemini' on Overview to pair an AI app.")
                    .color(palette.text_muted),
            );
        } else {
            for client in &snap.oauth_clients {
                Frame::NONE
                    .fill(palette.surface_sunken)
                    .stroke(Stroke::new(1.0_f32, palette.border))
                    .corner_radius(CornerRadius::same(radius::WELL))
                    .inner_margin(Margin::symmetric(14, 10))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            ui.vertical(|ui| {
                                ui.label(
                                    TextRole::LabelStrong
                                        .text(&client.client_name)
                                        .color(palette.text),
                                );
                                ui.label(
                                    TextRole::MonoSmall
                                        .text(format!(
                                            "{} · {} active token(s)",
                                            client.client_id, client.active_tokens
                                        ))
                                        .color(palette.text_muted),
                                );
                            });
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if danger_button(ui, palette, "Revoke Access").clicked() {
                                    if app.controller.revoke_oauth_client(&client.client_id) {
                                        app.show_toast(
                                            format!("Revoked {}", client.client_name),
                                            Tone::Warning,
                                        );
                                    } else {
                                        app.show_toast(
                                            "OAuth client was already revoked",
                                            Tone::Neutral,
                                        );
                                    }
                                }
                            });
                        });
                    });
                ui.add_space(6.0);
            }
        }
    });

    ui.add_space(space::CARD_GAP);

    card(ui, palette, |ui| {
        section_header(
            ui,
            palette,
            "Active MCP Sessions",
            Some("Live protocol sessions currently connected to your bridge."),
        );
        ui.add_space(space::MD);
        if snap.sessions.is_empty() {
            ui.label(
                TextRole::BodySmall
                    .text("No active MCP sessions right now.")
                    .color(palette.text_muted),
            );
        } else {
            for session in &snap.sessions {
                Frame::NONE
                    .fill(palette.surface_sunken)
                    .stroke(Stroke::new(1.0_f32, palette.border))
                    .corner_radius(CornerRadius::same(radius::WELL))
                    .inner_margin(Margin::symmetric(14, 10))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            ui.vertical(|ui| {
                                ui.label(
                                    TextRole::LabelStrong
                                        .text(format!(
                                            "{} ({})",
                                            session.client_name, session.actor
                                        ))
                                        .color(palette.text),
                                );
                                ui.label(
                                    TextRole::MonoSmall
                                        .text(format!(
                                            "MCP {} · {} · active {}",
                                            session.protocol_version,
                                            &session.id[..session.id.len().min(8)],
                                            session.last_seen_at.format("%H:%M:%S UTC")
                                        ))
                                        .color(palette.text_muted),
                                );
                            });
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if secondary_button(ui, palette, "End Session").clicked() {
                                    if app.controller.terminate_session(&session.id) {
                                        app.show_toast("Terminated MCP session", Tone::Primary);
                                    } else {
                                        app.show_toast("Session already ended", Tone::Neutral);
                                    }
                                }
                            });
                        });
                    });
                ui.add_space(6.0);
            }
        }
    });
}
