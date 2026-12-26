//! **Settings & Doctor** screen: Linear/Apple-style grouped setting rows for tunnel
//! provider, ports, command timeout, and asynchronous Toolchain Doctor checks.

use egui::{Align, ComboBox, Layout, Ui};
use localforge_core::TunnelKind;
use localforge_server::BridgeSnapshot;
use localforge_ui::{
    Palette, TextRole, Tone, card, divider, page_header, primary_button, secondary_button,
    section_header, setting_row, space, status_dot, toggle_switch,
};

use crate::app::LocalForgeApp;

/// Renders the **Settings & Doctor** tab.
#[allow(clippy::too_many_lines)]
pub fn settings(
    app: &mut LocalForgeApp,
    ui: &mut Ui,
    ctx: &egui::Context,
    palette: Palette,
    snap: &BridgeSnapshot,
) {
    page_header(
        ui,
        palette,
        "Settings & Toolchain Doctor",
        &format!("Configuration persisted at {}", snap.config_path.display()),
    );
    ui.add_space(space::LG);

    card(ui, palette, |ui| {
        section_header(
            ui,
            palette,
            "Tunnel & Network",
            Some("Control how cloud AI agents reach your machine securely."),
        );
        ui.add_space(space::MD);

        setting_row(
            ui,
            palette,
            "HTTPS Tunnel Provider",
            "Quick Tunnel needs zero accounts; Tailscale Funnel or Named Tunnel gives a permanent URL.",
            |ui| {
                ComboBox::from_id_salt("settings_tunnel_kind")
                    .width(240.0)
                    .selected_text(app.settings.tunnel_kind.to_string())
                    .show_ui(ui, |ui| {
                        ui.selectable_value(
                            &mut app.settings.tunnel_kind,
                            TunnelKind::CloudflareQuick,
                            "cloudflare-quick (zero-account)",
                        );
                        ui.selectable_value(
                            &mut app.settings.tunnel_kind,
                            TunnelKind::CloudflareNamed,
                            "cloudflare-named (permanent)",
                        );
                        ui.selectable_value(
                            &mut app.settings.tunnel_kind,
                            TunnelKind::TailscaleFunnel,
                            "tailscale-funnel (permanent *.ts.net)",
                        );
                        ui.selectable_value(
                            &mut app.settings.tunnel_kind,
                            TunnelKind::None,
                            "none (local HTTP / BYO proxy)",
                        );
                    });
            },
        );

        ui.add_space(space::SM);
        divider(ui, palette);
        ui.add_space(space::SM);

        setting_row(
            ui,
            palette,
            "Public HTTPS URL (Optional)",
            "Required for Cloudflare Named Tunnels or custom reverse proxies.",
            |ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut app.settings.public_url)
                        .hint_text("https://mcp.yourdomain.com")
                        .desired_width(240.0),
                );
            },
        );

        if app.settings.tunnel_kind == TunnelKind::CloudflareNamed {
            ui.add_space(space::SM);
            divider(ui, palette);
            ui.add_space(space::SM);
            setting_row(
                ui,
                palette,
                "Cloudflare Tunnel Token",
                "Token generated in Cloudflare Zero Trust dashboard.",
                |ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut app.settings.cloudflare_token)
                            .password(true)
                            .hint_text("eyJ...")
                            .desired_width(240.0),
                    );
                },
            );
        }

        ui.add_space(space::SM);
        divider(ui, palette);
        ui.add_space(space::SM);

        setting_row(
            ui,
            palette,
            "Local Browser Dashboard",
            "Also serve the localhost-only control dashboard in your web browser.",
            |ui| {
                let _ = toggle_switch(ui, palette, &mut app.settings.dashboard_enabled);
            },
        );

        ui.add_space(space::SM);
        divider(ui, palette);
        ui.add_space(space::SM);

        if ui.available_width() < 680.0 {
            ui.vertical(|ui| {
                ui.label(
                    TextRole::LabelStrong
                        .text("Ports & Command Timeout")
                        .color(palette.text),
                );
                ui.add(
                    egui::Label::new(
                        TextRole::BodySmall
                            .text("MCP listener port, Dashboard port, and max test/command timeout (seconds).")
                            .color(palette.text_muted),
                    )
                    .wrap(),
                );
                ui.add_space(space::SM);
                ui.horizontal_wrapped(|ui| {
                    ui.label(TextRole::Caption.text("MCP").color(palette.text_faint));
                    ui.add(
                        egui::TextEdit::singleline(&mut app.settings.mcp_port).desired_width(58.0),
                    );
                    ui.add_space(6.0);
                    ui.label(TextRole::Caption.text("DASH").color(palette.text_faint));
                    ui.add(
                        egui::TextEdit::singleline(&mut app.settings.dashboard_port)
                            .desired_width(58.0),
                    );
                    ui.add_space(6.0);
                    ui.label(TextRole::Caption.text("SEC").color(palette.text_faint));
                    ui.add(
                        egui::TextEdit::singleline(&mut app.settings.timeout_secs)
                            .desired_width(54.0),
                    );
                });
            });
        } else {
            setting_row(
                ui,
                palette,
                "Ports & Command Timeout",
                "MCP listener port, Dashboard port, and max test/command timeout (seconds).",
                |ui| {
                    ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                        ui.label(TextRole::Caption.text("MCP").color(palette.text_faint));
                        ui.add(
                            egui::TextEdit::singleline(&mut app.settings.mcp_port)
                                .desired_width(54.0),
                        );
                        ui.add_space(4.0);
                        ui.label(TextRole::Caption.text("DASH").color(palette.text_faint));
                        ui.add(
                            egui::TextEdit::singleline(&mut app.settings.dashboard_port)
                                .desired_width(54.0),
                        );
                        ui.add_space(4.0);
                        ui.label(TextRole::Caption.text("SEC").color(palette.text_faint));
                        ui.add(
                            egui::TextEdit::singleline(&mut app.settings.timeout_secs)
                                .desired_width(50.0),
                        );
                    });
                },
            );
        }

        ui.add_space(space::LG);
        ui.horizontal(|ui| {
            if primary_button(ui, palette, "Save & Restart Bridge").clicked() {
                app.apply_settings(ctx, true);
            }
            if secondary_button(ui, palette, "Save Only").clicked() {
                app.apply_settings(ctx, false);
            }
        });
    });

    ui.add_space(space::CARD_GAP);

    card(ui, palette, |ui| {
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                section_header(
                    ui,
                    palette,
                    "Toolchain Doctor",
                    Some("Health checks for local CLI tools used by LocalForge."),
                );
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if secondary_button(ui, palette, "Re-check").clicked() {
                    app.refresh_doctor(ctx);
                    app.show_toast("Checking local toolchain…", Tone::Primary);
                }
            });
        });
        ui.add_space(space::MD);

        let checks = app
            .doctor_results
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default();

        if checks.is_empty() {
            ui.label(
                TextRole::BodySmall
                    .text("Scanning local CLI tools…")
                    .color(palette.text_muted),
            );
        } else {
            let compact = ui.available_width() < 560.0;
            for (idx, check) in checks.iter().enumerate() {
                if idx > 0 {
                    ui.add_space(6.0);
                    divider(ui, palette);
                    ui.add_space(6.0);
                }
                if compact {
                    ui.vertical(|ui| {
                        ui.horizontal(|ui| {
                            status_dot(
                                ui,
                                palette,
                                if check.installed {
                                    Tone::Success
                                } else {
                                    Tone::Warning
                                },
                                if check.installed { "OK" } else { "MISSING" },
                            );
                            ui.add_space(6.0);
                            ui.label(TextRole::Mono.text(&check.name).color(palette.text));
                        });
                        ui.label(
                            TextRole::BodySmall
                                .text(format!("{} — {}", check.detail, check.purpose))
                                .color(palette.text_muted),
                        );
                    });
                } else {
                    ui.horizontal(|ui| {
                        status_dot(
                            ui,
                            palette,
                            if check.installed {
                                Tone::Success
                            } else {
                                Tone::Warning
                            },
                            if check.installed { "OK" } else { "MISSING" },
                        );
                        ui.add_space(8.0);
                        ui.label(TextRole::Mono.text(&check.name).color(palette.text));
                        ui.label(
                            TextRole::BodySmall
                                .text(&check.detail)
                                .color(palette.text_muted),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.label(
                                TextRole::Caption
                                    .text(&check.purpose)
                                    .color(palette.text_faint),
                            );
                        });
                    });
                }
            }
        }
    });
}
