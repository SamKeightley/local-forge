//! Individual tab views rendered inside the `LocalForge` desktop application.

use std::path::{Path, PathBuf};

use egui::{Align, ComboBox, CornerRadius, Frame, Layout, Margin, RichText, Stroke, Ui};
use localforge_core::{ApprovalDecision, AuditOutcome, PermissionTier, TunnelKind};
use localforge_server::{BridgePhase, BridgeSnapshot};
use localforge_ui::{
    ACCENT_CTA, ON_ACCENT_CTA, ON_GRADIENT, Palette, Tone, card, copy_well, danger_button,
    hero_card, primary_button, secondary_button, section_header, space, stat_tile, status_chip,
};

use crate::app::{AuditFilter, ConnectTab, LocalForgeApp, NavTab};

/// Renders the **Overview** screen with the brand-gradient hero banner, KPI tiles,
/// credentials, and recent agent activity preview.
#[allow(clippy::too_many_lines)]
pub fn overview(
    app: &mut LocalForgeApp,
    ui: &mut Ui,
    ctx: &egui::Context,
    palette: Palette,
    snap: &BridgeSnapshot,
) {
    // 1. Brand-gradient hero banner
    hero_card(ui, |ui| {
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.label(
                    RichText::new("CLOUD-TO-LOCAL MCP BRIDGE")
                        .size(11.0)
                        .strong()
                        .color(ON_GRADIENT.gamma_multiply(0.8)),
                );
                ui.add_space(4.0);
                let headline = match &snap.phase {
                    BridgePhase::Running => "Ready for Cloud Agents",
                    BridgePhase::Starting => "Negotiating HTTPS Tunnel…",
                    BridgePhase::Stopped => "Bridge Offline",
                    BridgePhase::Error(_) => "Startup Error",
                };
                ui.label(
                    RichText::new(headline)
                        .size(24.0)
                        .strong()
                        .color(ON_GRADIENT),
                );
                ui.add_space(4.0);
                ui.label(
                    RichText::new(format!("{}  ·  tunnel: {}", snap.mcp_url, snap.tunnel_kind))
                        .monospace()
                        .size(13.0)
                        .color(ON_GRADIENT.gamma_multiply(0.92)),
                );
            });

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let copy_cta =
                    egui::Button::new(RichText::new("Copy MCP URL").strong().color(ON_ACCENT_CTA))
                        .fill(ACCENT_CTA)
                        .stroke(Stroke::NONE)
                        .corner_radius(CornerRadius::same(10))
                        .min_size(egui::vec2(0.0, 38.0));
                if ui.add(copy_cta).clicked() {
                    ctx.copy_text(snap.mcp_url.clone());
                    app.show_toast("Copied MCP Endpoint URL", Tone::Success);
                }

                ui.add_space(space::SM);
                if snap.phase == BridgePhase::Running {
                    let test_btn =
                        egui::Button::new(RichText::new("Test Connection").color(ON_GRADIENT))
                            .fill(egui::Color32::from_rgba_unmultiplied(0, 0, 0, 60))
                            .stroke(Stroke::new(1.0_f32, ON_GRADIENT.gamma_multiply(0.45)))
                            .corner_radius(CornerRadius::same(10))
                            .min_size(egui::vec2(0.0, 38.0));
                    if ui.add(test_btn).clicked() {
                        app.run_probe(ctx, snap.mcp_url.clone(), snap.bearer_token.clone());
                        app.show_toast("Testing live MCP endpoint…", Tone::Primary);
                    }
                    ui.add_space(space::SM);
                }
                match snap.phase {
                    BridgePhase::Running => {
                        let stop_btn = egui::Button::new(RichText::new("Stop").color(ON_GRADIENT))
                            .fill(egui::Color32::from_rgba_unmultiplied(0, 0, 0, 60))
                            .stroke(Stroke::new(1.0_f32, ON_GRADIENT.gamma_multiply(0.35)))
                            .corner_radius(CornerRadius::same(10))
                            .min_size(egui::vec2(0.0, 38.0));
                        if ui.add(stop_btn).clicked() {
                            app.stop_bridge(ctx);
                            app.show_toast("Bridge stopped", Tone::Warning);
                        }
                    }
                    BridgePhase::Stopped | BridgePhase::Error(_) => {
                        let start_btn =
                            egui::Button::new(RichText::new("Start Bridge").color(ON_GRADIENT))
                                .fill(egui::Color32::from_rgba_unmultiplied(0, 0, 0, 60))
                                .stroke(Stroke::new(1.0_f32, ON_GRADIENT.gamma_multiply(0.45)))
                                .corner_radius(CornerRadius::same(10))
                                .min_size(egui::vec2(0.0, 38.0));
                        if ui.add(start_btn).clicked() {
                            app.start_bridge(ctx);
                            app.show_toast("Starting bridge…", Tone::Primary);
                        }
                    }
                    BridgePhase::Starting => {}
                }
            });
        });
    });

    if let BridgePhase::Error(err) = &snap.phase {
        ui.add_space(space::MD);
        alert_banner(ui, palette, &format!("Startup error: {err}"), Tone::Danger);
    } else if let Some(warn) = &snap.warning {
        ui.add_space(space::MD);
        alert_banner(
            ui,
            palette,
            &format!("Tunnel notice (running on localhost HTTP): {warn}"),
            Tone::Warning,
        );
    }

    if let Some(probe) = app.probe_result.lock().ok().and_then(|g| g.clone()) {
        ui.add_space(space::MD);
        alert_banner(
            ui,
            palette,
            &probe.detail,
            if probe.ok {
                Tone::Success
            } else {
                Tone::Danger
            },
        );
    }

    if snap.repos.is_empty() {
        ui.add_space(space::MD);
        card(ui, palette, |ui| {
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(
                        RichText::new("Add your first local repository")
                            .strong()
                            .size(15.0),
                    );
                    ui.label(
                        RichText::new("Pick any local Git repo folder so cloud agents can read, edit, run tests, and create PRs.")
                            .size(12.5)
                            .color(palette.text_muted),
                    );
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if primary_button(ui, palette, "Browse & Add Folder…").clicked()
                        && let Some(folder) = rfd::FileDialog::new().pick_folder()
                    {
                        let alias = derive_alias(&folder);
                        match app.controller.add_repo(
                            alias.clone(),
                            folder,
                            PermissionTier::Dev,
                            None,
                        ) {
                            Ok(_) => app.show_toast(
                                format!("Added repository '{alias}' (dev tier)"),
                                Tone::Success,
                            ),
                            Err(err) => app.show_toast(err.to_string(), Tone::Danger),
                        }
                    }
                });
            });
        });
    }

    // Pending approvals fast callout
    if !snap.pending_approvals.is_empty() {
        ui.add_space(space::MD);
        Frame::NONE
            .fill(palette.warning_soft)
            .stroke(Stroke::new(1.0_f32, palette.warning))
            .corner_radius(CornerRadius::same(12))
            .inner_margin(Margin::symmetric(16, 12))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(format!(
                            "{} agent action(s) waiting for your approval",
                            snap.pending_approvals.len()
                        ))
                        .strong()
                        .color(palette.warning),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if primary_button(ui, palette, "Review Approvals").clicked() {
                            app.tab = NavTab::Approvals;
                        }
                    });
                });
            });
    }

    // 2. KPI stat strip
    ui.add_space(space::LG);
    let enabled_repos = snap.repos.iter().filter(|r| r.enabled).count();
    ui.horizontal_wrapped(|ui| {
        stat_tile(
            ui,
            palette,
            "MCP Tools",
            &snap.tool_count.to_string(),
            Tone::Primary,
        );
        stat_tile(
            ui,
            palette,
            "Enabled Repos",
            &format!("{enabled_repos} / {}", snap.repos.len()),
            Tone::Success,
        );
        stat_tile(
            ui,
            palette,
            "Active Sessions",
            &snap.sessions.len().to_string(),
            Tone::Primary,
        );
        stat_tile(
            ui,
            palette,
            "Pending Approvals",
            &snap.pending_approvals.len().to_string(),
            if snap.pending_approvals.is_empty() {
                Tone::Neutral
            } else {
                Tone::Warning
            },
        );
    });

    // 3. Quick Connect & Authentication card
    ui.add_space(space::LG);
    card(ui, palette, |ui| {
        ui.horizontal(|ui| {
            section_header(
                ui,
                palette,
                "Quick Connect",
                Some("Everything you need to connect cloud chat UIs, Gemini CLI, or local IDE agents."),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                for (tab, label) in [
                    (ConnectTab::Stdio, "Local stdio"),
                    (ConnectTab::CliHttp, "Gemini CLI / IDE"),
                    (ConnectTab::WebChat, "Web Chat (OAuth)"),
                ] {
                    let resp = if app.connect_tab == tab {
                        primary_button(ui, palette, label)
                    } else {
                        secondary_button(ui, palette, label)
                    };
                    if resp.clicked() {
                        app.connect_tab = tab;
                    }
                }
            });
        });
        ui.add_space(space::MD);

        match app.connect_tab {
            ConnectTab::WebChat => {
                // 1-Click Connect buttons that copy the URL, open a 90s zero-typing
                // OAuth auto-pairing window, and launch the target AI connector page.
                ui.horizontal_wrapped(|ui| {
                    if primary_button(ui, palette, "1-Click Connect to Gemini").clicked() {
                        ctx.copy_text(snap.mcp_url.clone());
                        app.controller.open_pairing_window(90);
                        ctx.open_url(egui::OpenUrl::new_tab(
                            "https://gemini.google.com/customize/connectors",
                        ));
                        app.show_toast(
                            "URL copied & 90s Auto-Pairing opened — paste into Gemini!",
                            Tone::Success,
                        );
                    }
                    if secondary_button(ui, palette, "Connect to Claude").clicked() {
                        ctx.copy_text(snap.mcp_url.clone());
                        app.controller.open_pairing_window(90);
                        ctx.open_url(egui::OpenUrl::new_tab(
                            "https://claude.ai/settings/connectors",
                        ));
                        app.show_toast(
                            "URL copied & 90s Auto-Pairing opened — paste into Claude!",
                            Tone::Success,
                        );
                    }
                    if secondary_button(ui, palette, "Connect to ChatGPT").clicked() {
                        ctx.copy_text(snap.mcp_url.clone());
                        app.controller.open_pairing_window(90);
                        ctx.open_url(egui::OpenUrl::new_tab(
                            "https://chatgpt.com/#settings/Connectors",
                        ));
                        app.show_toast(
                            "URL copied & 90s Auto-Pairing opened — paste into ChatGPT!",
                            Tone::Success,
                        );
                    }
                });

                if let Some(secs) = snap.pairing_window_secs {
                    ui.add_space(space::SM);
                    Frame::NONE
                        .fill(palette.success_soft)
                        .stroke(Stroke::new(1.0_f32, palette.success))
                        .corner_radius(CornerRadius::same(10))
                        .inner_margin(Margin::symmetric(12, 9))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(format!(
                                        "Auto-Pairing Active ({secs}s left) — paste URL in your AI app; OAuth will approve automatically with no code needed."
                                    ))
                                    .strong()
                                    .size(12.5)
                                    .color(palette.success),
                                );
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if secondary_button(ui, palette, "Cancel").clicked() {
                                        app.controller.close_pairing_window();
                                    }
                                });
                            });
                        });
                }

                ui.add_space(space::SM);
                if copy_well(
                    ui,
                    palette,
                    "1. Paste this MCP Server URL into Gemini / Claude / ChatGPT",
                    &snap.mcp_url,
                    &snap.mcp_url,
                ) {
                    app.show_toast("Copied MCP Endpoint URL", Tone::Success);
                }

                ui.add_space(space::SM);
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.set_min_width((ui.available_width() - 100.0).max(200.0));
                        if copy_well(
                            ui,
                            palette,
                            "2. Enter this Pairing Code on the OAuth browser consent screen",
                            &snap.pairing_code,
                            &snap.pairing_code,
                        ) {
                            app.show_toast("Copied Pairing Code", Tone::Success);
                        }
                    });
                    if secondary_button(ui, palette, "Rotate").clicked() {
                        let _ = app.controller.rotate_pairing_code();
                        app.show_toast("Rotated OAuth pairing code", Tone::Primary);
                    }
                });

                ui.add_space(space::SM);
                let toggle_label = if app.show_manual_oauth {
                    "Hide Manual OAuth Client ID / Secret"
                } else {
                    "Need Manual OAuth Client ID / Secret? (if connector doesn't auto-register)"
                };
                if secondary_button(ui, palette, toggle_label).clicked() {
                    app.show_manual_oauth = !app.show_manual_oauth;
                }
                if app.show_manual_oauth {
                    ui.add_space(space::SM);
                    if copy_well(
                        ui,
                        palette,
                        "Manual OAuth Client ID",
                        &snap.manual_client_id,
                        &snap.manual_client_id,
                    ) {
                        app.show_toast("Copied OAuth Client ID", Tone::Success);
                    }
                    ui.add_space(space::XS);
                    if copy_well(
                        ui,
                        palette,
                        "Manual OAuth Client Secret",
                        &snap.manual_client_secret,
                        &snap.manual_client_secret,
                    ) {
                        app.show_toast("Copied OAuth Client Secret", Tone::Success);
                    }
                }
            }
            ConnectTab::CliHttp => {
                let snippet = format!(
                    "{{\n  \"mcpServers\": {{\n    \"localforge\": {{\n      \"httpUrl\": \"{}\",\n      \"headers\": {{\n        \"Authorization\": \"Bearer {}\"\n      }}\n    }}\n  }}\n}}",
                    snap.mcp_url, snap.bearer_token
                );
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(
                            "Paste into ~/.gemini/settings.json or your IDE MCP settings:",
                        )
                        .size(12.5)
                        .color(palette.text_muted),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if primary_button(ui, palette, "Copy JSON Config").clicked() {
                            ctx.copy_text(snippet.clone());
                            app.show_toast("Copied HTTP MCP JSON config", Tone::Success);
                        }
                    });
                });
                ui.add_space(space::SM);
                let masked = "••••••••••••••••••••••••••••••••";
                let display_tok = if app.reveal_token {
                    snap.bearer_token.as_str()
                } else {
                    masked
                };
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.set_min_width((ui.available_width() - 185.0).max(200.0));
                        if copy_well(
                            ui,
                            palette,
                            "Persistent Bearer Token",
                            display_tok,
                            &snap.bearer_token,
                        ) {
                            app.show_toast("Copied Bearer Token", Tone::Success);
                        }
                    });
                    let eye_label = if app.reveal_token { "Hide" } else { "Reveal" };
                    if secondary_button(ui, palette, eye_label).clicked() {
                        app.reveal_token = !app.reveal_token;
                    }
                    if danger_button(ui, palette, "Rotate").clicked() {
                        match app.controller.rotate_bearer_token() {
                            Ok(_) => {
                                app.show_toast("Rotated and saved Bearer token", Tone::Warning);
                            }
                            Err(e) => {
                                app.show_toast(format!("Token rotate failed: {e}"), Tone::Danger);
                            }
                        }
                    }
                });
            }
            ConnectTab::Stdio => {
                let exe_hint = std::env::current_exe()
                    .ok()
                    .and_then(|p| {
                        p.parent().map(|d| {
                            d.join(if cfg!(windows) {
                                "localforge.exe"
                            } else {
                                "localforge"
                            })
                        })
                    })
                    .map_or_else(|| "localforge".to_owned(), |p| p.display().to_string());
                let escaped_exe = exe_hint.replace('\\', "\\\\");
                let snippet = format!(
                    "{{\n  \"mcpServers\": {{\n    \"localforge\": {{\n      \"command\": \"{escaped_exe}\",\n      \"args\": [\"stdio\"]\n    }}\n  }}\n}}"
                );
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(
                            "Zero-port local stdio mode for Gemini CLI, Claude Desktop, or IDEs:",
                        )
                        .size(12.5)
                        .color(palette.text_muted),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if primary_button(ui, palette, "Copy stdio JSON").clicked() {
                            ctx.copy_text(snippet.clone());
                            app.show_toast("Copied stdio MCP JSON config", Tone::Success);
                        }
                    });
                });
                ui.add_space(space::SM);
                Frame::NONE
                    .fill(palette.surface_sunken)
                    .stroke(Stroke::new(1.0_f32, palette.border))
                    .corner_radius(CornerRadius::same(8))
                    .inner_margin(Margin::same(12))
                    .show(ui, |ui| {
                        ui.label(RichText::new(&snippet).monospace().size(12.0));
                    });
            }
        }

        if let Some(dash_url) = &snap.dashboard_url {
            ui.add_space(space::SM);
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("Local Web Dashboard also live at:")
                        .size(12.0)
                        .color(palette.text_muted),
                );
                ui.hyperlink_to(RichText::new(dash_url).monospace().size(12.0), dash_url);
            });
        }
    });

    // 4. Recent activity preview
    ui.add_space(space::LG);
    card(ui, palette, |ui| {
        ui.horizontal(|ui| {
            section_header(ui, palette, "Recent Agent Activity", None);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if secondary_button(ui, palette, "View Full Log").clicked() {
                    app.tab = NavTab::Activity;
                }
            });
        });
        ui.add_space(space::SM);
        if snap.recent_audit.is_empty() {
            ui.label(
                RichText::new("No agent tool calls recorded yet.")
                    .color(palette.text_muted)
                    .size(13.0),
            );
        } else {
            for ev in snap.recent_audit.iter().take(6) {
                audit_row(ui, palette, ev);
                ui.add_space(6.0);
            }
        }
    });
}

/// Renders the **Approvals** tab for live human-in-the-loop mutation gating.
pub fn approvals(app: &mut LocalForgeApp, ui: &mut Ui, palette: Palette, snap: &BridgeSnapshot) {
    section_header(
        ui,
        palette,
        "Pending Agent Approvals",
        Some(
            "Enable 'Approve Writes' on any repository to review mutating agent tool calls here before they execute.",
        ),
    );
    ui.add_space(space::LG);

    if snap.pending_approvals.is_empty() {
        card(ui, palette, |ui| {
            ui.label(
                RichText::new("All clear — no pending agent actions waiting for approval.")
                    .color(palette.text_muted)
                    .size(14.0),
            );
        });
        return;
    }

    for item in &snap.pending_approvals {
        card(ui, palette, |ui| {
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.horizontal(|ui| {
                        status_chip(ui, palette, &item.tool, Tone::Warning);
                        status_chip(ui, palette, &item.repo, Tone::Primary);
                        ui.label(
                            RichText::new(format!(
                                "{} · {}",
                                item.actor,
                                item.created_at.format("%H:%M:%S UTC")
                            ))
                            .size(12.0)
                            .color(palette.text_muted),
                        );
                    });
                    ui.add_space(space::SM);
                    ui.label(
                        RichText::new(if item.summary.is_empty() {
                            "(no arguments)"
                        } else {
                            &item.summary
                        })
                        .monospace()
                        .size(12.5)
                        .color(palette.text),
                    );
                });

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if primary_button(ui, palette, "Approve").clicked() {
                        let _ = app
                            .controller
                            .resolve_approval(item.id, ApprovalDecision::Approve);
                        app.show_toast(format!("Approved {}", item.tool), Tone::Success);
                    }
                    ui.add_space(space::SM);
                    if danger_button(ui, palette, "Deny").clicked() {
                        let _ = app
                            .controller
                            .resolve_approval(item.id, ApprovalDecision::Deny);
                        app.show_toast(format!("Denied {}", item.tool), Tone::Danger);
                    }
                });
            });
        });
        ui.add_space(space::SM);
    }
}

/// Renders the **Repositories** tab with native OS folder picker and live policy toggles.
#[allow(clippy::too_many_lines)]
pub fn repositories(app: &mut LocalForgeApp, ui: &mut Ui, palette: Palette, snap: &BridgeSnapshot) {
    section_header(
        ui,
        palette,
        "Registered Local Repositories",
        Some(
            "Repositories are sandboxed by canonical path. Changes apply immediately to connected cloud agents.",
        ),
    );
    ui.add_space(space::LG);

    // Add repo card
    card(ui, palette, |ui| {
        ui.label(RichText::new("Add Repository").strong().size(14.5));
        ui.add_space(space::SM);

        ui.horizontal(|ui| {
            ui.label(RichText::new("Folder:").color(palette.text_muted));
            ui.add(
                egui::TextEdit::singleline(&mut app.add_repo.path)
                    .hint_text("D:\\projects\\my-repo")
                    .desired_width(360.0),
            );
            if secondary_button(ui, palette, "Browse…").clicked()
                && let Some(folder) = rfd::FileDialog::new().pick_folder()
            {
                if app.add_repo.name.trim().is_empty() {
                    app.add_repo.name = derive_alias(&folder);
                }
                app.add_repo.path = folder.display().to_string();
            }
        });

        ui.add_space(space::SM);
        ui.horizontal(|ui| {
            ui.label(RichText::new("Alias:").color(palette.text_muted));
            ui.add(
                egui::TextEdit::singleline(&mut app.add_repo.name)
                    .hint_text("my-repo")
                    .desired_width(160.0),
            );

            ui.add_space(space::SM);
            ui.label(RichText::new("Tier:").color(palette.text_muted));
            ComboBox::from_id_salt("add_repo_tier")
                .selected_text(app.add_repo.tier.to_string())
                .show_ui(ui, |ui| {
                    ui.selectable_value(
                        &mut app.add_repo.tier,
                        PermissionTier::ReadOnly,
                        "read-only",
                    );
                    ui.selectable_value(&mut app.add_repo.tier, PermissionTier::Dev, "dev");
                    ui.selectable_value(&mut app.add_repo.tier, PermissionTier::Full, "full");
                });

            ui.add_space(space::SM);
            ui.add(
                egui::TextEdit::singleline(&mut app.add_repo.description)
                    .hint_text("Optional description")
                    .desired_width(180.0),
            );

            if primary_button(ui, palette, "Add Repo").clicked() {
                let raw_path = PathBuf::from(app.add_repo.path.trim());
                let alias = if app.add_repo.name.trim().is_empty() {
                    derive_alias(&raw_path)
                } else {
                    app.add_repo.name.trim().to_owned()
                };
                let desc = if app.add_repo.description.trim().is_empty() {
                    None
                } else {
                    Some(app.add_repo.description.trim().to_owned())
                };
                match app
                    .controller
                    .add_repo(alias.clone(), raw_path, app.add_repo.tier, desc)
                {
                    Ok(_) => {
                        app.add_repo.name.clear();
                        app.add_repo.path.clear();
                        app.add_repo.description.clear();
                        app.show_toast(format!("Added repository '{alias}'"), Tone::Success);
                    }
                    Err(err) => app.show_toast(err.to_string(), Tone::Danger),
                }
            }
        });
    });

    ui.add_space(space::LG);

    if snap.repos.is_empty() {
        card(ui, palette, |ui| {
            ui.label(
                RichText::new("No repositories registered yet. Use Browse… above to register your first local repo.")
                    .color(palette.text_muted),
            );
        });
        return;
    }

    for repo in &snap.repos {
        card(ui, palette, |ui| {
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(&repo.name)
                                .monospace()
                                .strong()
                                .size(15.0)
                                .color(palette.text),
                        );
                        let tier_tone = match repo.tier {
                            PermissionTier::ReadOnly => Tone::Neutral,
                            PermissionTier::Dev => Tone::Primary,
                            PermissionTier::Full => Tone::Warning,
                        };
                        status_chip(ui, palette, &repo.tier.to_string(), tier_tone);
                        if !repo.enabled {
                            status_chip(ui, palette, "disabled", Tone::Danger);
                        }
                    });
                    ui.label(
                        RichText::new(repo.path.display().to_string())
                            .monospace()
                            .size(12.0)
                            .color(palette.text_muted),
                    );
                    if let Some(desc) = &repo.description {
                        ui.label(RichText::new(desc).size(12.0).color(palette.text_faint));
                    }
                });

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if danger_button(ui, palette, "Remove").clicked() {
                        match app.controller.remove_repo(&repo.name) {
                            Ok(()) => {
                                app.show_toast(format!("Removed '{}'", repo.name), Tone::Warning);
                            }
                            Err(e) => app.show_toast(e.to_string(), Tone::Danger),
                        }
                    }

                    ui.add_space(space::SM);
                    let mut tier = repo.tier;
                    ComboBox::from_id_salt(format!("tier_{}", repo.name))
                        .width(96.0)
                        .selected_text(tier.to_string())
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut tier, PermissionTier::ReadOnly, "read-only");
                            ui.selectable_value(&mut tier, PermissionTier::Dev, "dev");
                            ui.selectable_value(&mut tier, PermissionTier::Full, "full");
                        });
                    if tier != repo.tier {
                        let _ =
                            app.controller
                                .update_repo(&repo.name, None, Some(tier), None, None);
                        app.show_toast(format!("{} tier -> {tier}", repo.name), Tone::Primary);
                    }
                });
            });

            ui.add_space(space::SM);
            ui.horizontal(|ui| {
                let mut enabled = repo.enabled;
                if ui.checkbox(&mut enabled, "Enabled").changed() {
                    let _ = app
                        .controller
                        .update_repo(&repo.name, Some(enabled), None, None, None);
                }
                ui.add_space(space::MD);

                let mut protect_env = repo.protect_env_files;
                if ui
                    .checkbox(&mut protect_env, "Protect .env files")
                    .changed()
                {
                    let _ =
                        app.controller
                            .update_repo(&repo.name, None, None, Some(protect_env), None);
                }
                ui.add_space(space::MD);

                let mut require_approval = repo.require_approval;
                if ui
                    .checkbox(&mut require_approval, "Approve Writes in UI")
                    .changed()
                {
                    let _ = app.controller.update_repo(
                        &repo.name,
                        None,
                        None,
                        None,
                        Some(require_approval),
                    );
                }
            });
        });
        ui.add_space(space::SM);
    }
}

/// Renders the **Activity** tab with outcome filtering and live audit log search.
pub fn activity(app: &mut LocalForgeApp, ui: &mut Ui, palette: Palette, snap: &BridgeSnapshot) {
    section_header(
        ui,
        palette,
        "Live Agent Activity & Audit Trail",
        Some("Every MCP tool call, resource read, and OAuth event is logged here in real time."),
    );
    ui.add_space(space::MD);

    ui.horizontal(|ui| {
        for (filter, label) in [
            (AuditFilter::All, "All"),
            (AuditFilter::Success, "Success"),
            (AuditFilter::Denied, "Denied"),
            (AuditFilter::Error, "Errors"),
        ] {
            let selected = app.audit_filter == filter;
            let resp = if selected {
                primary_button(ui, palette, label)
            } else {
                secondary_button(ui, palette, label)
            };
            if resp.clicked() {
                app.audit_filter = filter;
            }
        }
        ui.add_space(space::MD);
        ui.add(
            egui::TextEdit::singleline(&mut app.audit_search)
                .hint_text("Filter by tool, repo, or actor…")
                .desired_width(240.0),
        );
    });

    ui.add_space(space::MD);
    let needle = app.audit_search.trim().to_ascii_lowercase();
    let filtered: Vec<_> = snap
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
        card(ui, palette, |ui| {
            ui.label(
                RichText::new("No matching audit events.")
                    .color(palette.text_muted)
                    .size(13.0),
            );
        });
        return;
    }

    for ev in filtered {
        audit_row(ui, palette, ev);
        ui.add_space(6.0);
    }
}

/// Renders the **Clients & Auth** tab for active MCP sessions and OAuth 2.1 clients.
#[allow(clippy::too_many_lines)]
pub fn clients(app: &mut LocalForgeApp, ui: &mut Ui, palette: Palette, snap: &BridgeSnapshot) {
    section_header(
        ui,
        palette,
        "Connected Clients & OAuth 2.1 Access",
        Some("Revoke any remote cloud agent or terminate active MCP sessions with one click."),
    );
    ui.add_space(space::LG);

    card(ui, palette, |ui| {
        ui.label(
            RichText::new("Authorized OAuth 2.1 Clients")
                .strong()
                .size(14.5),
        );
        ui.add_space(space::SM);
        if snap.oauth_clients.is_empty() {
            ui.label(
                RichText::new("No OAuth clients authorized yet. Paste your MCP URL into Claude or ChatGPT to begin OAuth pairing.")
                    .color(palette.text_muted),
            );
        } else {
            for client in &snap.oauth_clients {
                Frame::NONE
                    .fill(palette.surface_sunken)
                    .stroke(Stroke::new(1.0_f32, palette.border))
                    .corner_radius(CornerRadius::same(10))
                    .inner_margin(Margin::symmetric(12, 10))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.vertical(|ui| {
                                ui.label(RichText::new(&client.client_name).strong());
                                ui.label(
                                    RichText::new(format!(
                                        "{} · {} active token(s)",
                                        client.client_id, client.active_tokens
                                    ))
                                    .monospace()
                                    .size(12.0)
                                    .color(palette.text_muted),
                                );
                            });
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if danger_button(ui, palette, "Revoke").clicked() {
                                    let _ = app.controller.revoke_oauth_client(&client.client_id);
                                    app.show_toast(
                                        format!("Revoked {}", client.client_name),
                                        Tone::Warning,
                                    );
                                }
                            });
                        });
                    });
                ui.add_space(6.0);
            }
        }
    });

    ui.add_space(space::LG);

    card(ui, palette, |ui| {
        ui.label(RichText::new("Active MCP Sessions").strong().size(14.5));
        ui.add_space(space::SM);
        if snap.sessions.is_empty() {
            ui.label(RichText::new("No active MCP sessions.").color(palette.text_muted));
        } else {
            for session in &snap.sessions {
                Frame::NONE
                    .fill(palette.surface_sunken)
                    .stroke(Stroke::new(1.0_f32, palette.border))
                    .corner_radius(CornerRadius::same(10))
                    .inner_margin(Margin::symmetric(12, 10))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.vertical(|ui| {
                                ui.label(
                                    RichText::new(format!(
                                        "{} ({})",
                                        session.client_name, session.actor
                                    ))
                                    .strong(),
                                );
                                ui.label(
                                    RichText::new(format!(
                                        "MCP {} · id {} · last seen {}",
                                        session.protocol_version,
                                        &session.id[..session.id.len().min(8)],
                                        session.last_seen_at.format("%H:%M:%S UTC")
                                    ))
                                    .monospace()
                                    .size(12.0)
                                    .color(palette.text_muted),
                                );
                            });
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if secondary_button(ui, palette, "End Session").clicked() {
                                    let _ = app.controller.terminate_session(&session.id);
                                    app.show_toast("Terminated MCP session", Tone::Primary);
                                }
                            });
                        });
                    });
                ui.add_space(6.0);
            }
        }
    });
}

/// Renders the **Settings & Doctor** tab for tunnel/server configuration and CLI health checks.
#[allow(clippy::too_many_lines)]
pub fn settings(
    app: &mut LocalForgeApp,
    ui: &mut Ui,
    ctx: &egui::Context,
    palette: Palette,
    snap: &BridgeSnapshot,
) {
    section_header(
        ui,
        palette,
        "Settings & Toolchain Doctor",
        Some(&format!("Config file: {}", snap.config_path.display())),
    );
    ui.add_space(space::LG);

    card(ui, palette, |ui| {
        ui.label(
            RichText::new("Tunnel & Server Configuration")
                .strong()
                .size(14.5),
        );
        ui.add_space(space::SM);

        ui.horizontal(|ui| {
            ui.label(RichText::new("Tunnel Provider:").color(palette.text_muted));
            ComboBox::from_id_salt("settings_tunnel_kind")
                .selected_text(app.settings.tunnel_kind.to_string())
                .show_ui(ui, |ui| {
                    ui.selectable_value(
                        &mut app.settings.tunnel_kind,
                        TunnelKind::CloudflareQuick,
                        "cloudflare-quick (zero-account HTTPS)",
                    );
                    ui.selectable_value(
                        &mut app.settings.tunnel_kind,
                        TunnelKind::CloudflareNamed,
                        "cloudflare-named (permanent domain)",
                    );
                    ui.selectable_value(
                        &mut app.settings.tunnel_kind,
                        TunnelKind::TailscaleFunnel,
                        "tailscale-funnel (permanent *.ts.net)",
                    );
                    ui.selectable_value(
                        &mut app.settings.tunnel_kind,
                        TunnelKind::None,
                        "none (local HTTP / custom proxy)",
                    );
                });
        });

        ui.add_space(space::SM);
        ui.horizontal(|ui| {
            ui.label(RichText::new("Public URL (optional):").color(palette.text_muted));
            ui.add(
                egui::TextEdit::singleline(&mut app.settings.public_url)
                    .hint_text("https://mcp.yourdomain.com")
                    .desired_width(320.0),
            );
        });

        if app.settings.tunnel_kind == TunnelKind::CloudflareNamed {
            ui.add_space(space::SM);
            ui.horizontal(|ui| {
                ui.label(RichText::new("Cloudflare Tunnel Token:").color(palette.text_muted));
                ui.add(
                    egui::TextEdit::singleline(&mut app.settings.cloudflare_token)
                        .password(true)
                        .hint_text("eyJ...")
                        .desired_width(320.0),
                );
            });
        }

        ui.add_space(space::SM);
        ui.horizontal(|ui| {
            ui.label(RichText::new("MCP Port:").color(palette.text_muted));
            ui.add(egui::TextEdit::singleline(&mut app.settings.mcp_port).desired_width(72.0));
            ui.add_space(space::MD);
            ui.label(RichText::new("Web Dashboard Port:").color(palette.text_muted));
            ui.add(
                egui::TextEdit::singleline(&mut app.settings.dashboard_port).desired_width(72.0),
            );
            ui.add_space(space::MD);
            ui.label(RichText::new("Cmd Timeout (s):").color(palette.text_muted));
            ui.add(egui::TextEdit::singleline(&mut app.settings.timeout_secs).desired_width(64.0));
        });

        ui.add_space(space::SM);
        ui.checkbox(
            &mut app.settings.dashboard_enabled,
            "Also serve localhost-only browser Web Dashboard",
        );

        ui.add_space(space::MD);
        ui.horizontal(|ui| {
            if primary_button(ui, palette, "Save & Restart Bridge").clicked() {
                app.apply_settings(ctx, true);
            }
            if secondary_button(ui, palette, "Save Only").clicked() {
                app.apply_settings(ctx, false);
            }
        });
    });

    ui.add_space(space::LG);

    card(ui, palette, |ui| {
        ui.horizontal(|ui| {
            ui.label(RichText::new("Local Toolchain Doctor").strong().size(14.5));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if secondary_button(ui, palette, "Re-check").clicked() {
                    app.refresh_doctor(ctx);
                    app.show_toast("Checking local toolchain…", Tone::Primary);
                }
            });
        });
        ui.add_space(space::SM);

        let checks = app
            .doctor_results
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default();

        if checks.is_empty() {
            ui.label(RichText::new("Scanning local CLI tools…").color(palette.text_muted));
        } else {
            for check in &checks {
                Frame::NONE
                    .fill(palette.surface_sunken)
                    .stroke(Stroke::new(1.0_f32, palette.border))
                    .corner_radius(CornerRadius::same(8))
                    .inner_margin(Margin::symmetric(12, 8))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            status_chip(
                                ui,
                                palette,
                                if check.installed { "OK" } else { "MISSING" },
                                if check.installed {
                                    Tone::Success
                                } else {
                                    Tone::Warning
                                },
                            );
                            ui.label(RichText::new(&check.name).monospace().strong());
                            ui.label(RichText::new(&check.detail).size(12.5).color(palette.text));
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                ui.label(
                                    RichText::new(&check.purpose)
                                        .size(11.5)
                                        .color(palette.text_faint),
                                );
                            });
                        });
                    });
                ui.add_space(4.0);
            }
        }
    });
}

fn alert_banner(ui: &mut Ui, palette: Palette, message: &str, tone: Tone) {
    let (fg, bg) = tone.colors(palette);
    Frame::NONE
        .fill(bg)
        .stroke(Stroke::new(1.0_f32, fg.gamma_multiply(0.55)))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::symmetric(14, 10))
        .show(ui, |ui| {
            ui.label(RichText::new(message).size(12.5).color(fg));
        });
}

fn audit_row(ui: &mut Ui, palette: Palette, ev: &localforge_core::AuditEvent) {
    let (tone, label) = match ev.outcome {
        AuditOutcome::Success => (Tone::Success, "success"),
        AuditOutcome::Denied => (Tone::Warning, "denied"),
        AuditOutcome::Error => (Tone::Danger, "error"),
    };

    Frame::NONE
        .fill(palette.surface)
        .stroke(Stroke::new(1.0_f32, palette.border))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::symmetric(12, 9))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                let heading = ev
                    .repo
                    .as_deref()
                    .map_or_else(|| ev.action.clone(), |r| format!("{} [{}]", ev.action, r));
                ui.label(RichText::new(heading).monospace().strong().size(13.0));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    status_chip(
                        ui,
                        palette,
                        &format!("{label} · {}ms", ev.duration_ms),
                        tone,
                    );
                    ui.label(
                        RichText::new(format!(
                            "{} · {}",
                            ev.actor,
                            ev.timestamp.format("%H:%M:%S")
                        ))
                        .size(11.5)
                        .color(palette.text_faint),
                    );
                });
            });
            if !ev.summary.is_empty() {
                ui.add_space(2.0);
                ui.label(
                    RichText::new(&ev.summary)
                        .monospace()
                        .size(12.0)
                        .color(palette.text_muted),
                );
            }
        });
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
    let trimmed = cleaned.trim_start_matches(['.', '-']);
    if trimmed.is_empty() {
        "repo".to_owned()
    } else {
        trimmed.to_owned()
    }
}
