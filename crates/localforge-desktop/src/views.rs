//! Redesigned desktop screens built with progressive disclosure, clear visual
//! hierarchy, smooth toggles, segmented controls, and centered architectural rhythm.

use std::path::{Path, PathBuf};

use egui::{
    Align, Color32, ComboBox, CornerRadius, Frame, Layout, Margin, Sense, Stroke, Ui, Vec2, pos2,
    vec2,
};
use localforge_core::{ApprovalDecision, AuditOutcome, PermissionTier, TunnelKind};
use localforge_server::{BridgePhase, BridgeSnapshot};
use localforge_ui::{
    ACCENT_CTA, Icon, ON_ACCENT_CTA, ON_GRADIENT, Palette, TextRole, Tone, card, copy_well,
    copy_well_with_actions, danger_button, divider, empty_state, hero_card, hero_ghost_button,
    page_header, primary_button, secondary_button, section_header, segmented_control, setting_row,
    space, stat_tile, status_chip, status_dot, toggle_switch,
};

use crate::app::{AuditFilter, ConnectTab, LocalForgeApp, NavTab};

/// Renders the **Overview** screen: 3-step setup rail, rounded-gradient hero banner,
/// 4-column equal-width KPI grid, Quick Connect card, and recent activity feed.
#[allow(clippy::too_many_lines)]
pub fn overview(
    app: &mut LocalForgeApp,
    ui: &mut Ui,
    ctx: &egui::Context,
    palette: Palette,
    snap: &BridgeSnapshot,
) {
    // 1. Guided 3-step onboarding rail (shows live completion at a glance)
    setup_progress_rail(app, ui, palette, snap);
    ui.add_space(space::MD);

    // 2. Brand-gradient hero banner — single unmistakable primary focal point
    hero_card(ui, |ui| {
        ui.horizontal(|ui| {
            let (status_text, is_live) = match &snap.phase {
                BridgePhase::Running if snap.mcp_url.starts_with("https://") => {
                    ("PUBLIC HTTPS TUNNEL LIVE", true)
                }
                BridgePhase::Running => ("LOCAL HTTP LIVE", true),
                BridgePhase::Starting => ("NEGOTIATING TUNNEL…", false),
                BridgePhase::Stopped => ("BRIDGE STOPPED", false),
                BridgePhase::Error(_) => ("STARTUP ERROR", false),
            };
            let dot_color = if is_live {
                Color32::from_rgb(0x6e, 0xe7, 0xb7)
            } else {
                Color32::from_rgb(0xfd, 0xe6, 0x8a)
            };
            let (dr, _) = ui.allocate_exact_size(vec2(10.0, 10.0), Sense::hover());
            ui.painter()
                .circle_filled(dr.center(), 5.0, dot_color.gamma_multiply(0.3));
            ui.painter().circle_filled(dr.center(), 3.2, dot_color);
            ui.label(
                TextRole::Caption
                    .text(status_text)
                    .color(ON_GRADIENT.gamma_multiply(0.88)),
            );

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if snap.phase == BridgePhase::Running
                    && hero_ghost_button(ui, "Test Connection").clicked()
                {
                    app.run_probe(ctx, snap.mcp_url.clone(), snap.bearer_token.clone());
                    app.show_toast("Testing live MCP endpoint…", Tone::Primary);
                }
            });
        });

        ui.add_space(space::SM);
        let headline = match &snap.phase {
            BridgePhase::Running => "Ready for Cloud Agents",
            BridgePhase::Starting => "Opening Encrypted HTTPS Tunnel…",
            BridgePhase::Stopped => "Bridge Offline",
            BridgePhase::Error(_) => "Unable to Start Bridge",
        };
        ui.label(TextRole::Hero.text(headline).color(ON_GRADIENT));
        ui.add_space(space::SM);

        // Frosted URL pill well inside the hero card (wraps cleanly on narrow windows)
        Frame::NONE
            .fill(Color32::from_rgba_unmultiplied(6, 17, 28, 105))
            .stroke(Stroke::new(1.0_f32, ON_GRADIENT.gamma_multiply(0.22)))
            .corner_radius(CornerRadius::same(10))
            .inner_margin(Margin::symmetric(14, 10))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    let url_w = (ui.available_width() - 96.0).max(140.0);
                    ui.vertical(|ui| {
                        ui.set_max_width(url_w);
                        ui.add(
                            egui::Label::new(TextRole::Mono.text(&snap.mcp_url).color(ON_GRADIENT))
                                .wrap(),
                        );
                    });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let copy_inline = egui::Button::new(
                            TextRole::Caption.text("Copy URL").color(ON_GRADIENT),
                        )
                        .fill(Color32::from_rgba_unmultiplied(255, 255, 255, 28))
                        .stroke(Stroke::NONE)
                        .corner_radius(CornerRadius::same(6))
                        .min_size(vec2(0.0, 26.0));
                        if ui.add(copy_inline).clicked() {
                            ctx.copy_text(snap.mcp_url.clone());
                            app.show_toast("Copied MCP Endpoint URL", Tone::Success);
                        }
                    });
                });
            });

        ui.add_space(space::MD);
        // One clear primary CTA + quiet secondary agent shortcuts
        ui.horizontal_wrapped(|ui| {
            let primary_cta = egui::Button::new(
                TextRole::LabelStrong
                    .text("Connect to Gemini")
                    .color(ON_ACCENT_CTA),
            )
            .fill(ACCENT_CTA)
            .stroke(Stroke::NONE)
            .corner_radius(CornerRadius::same(10))
            .min_size(vec2(0.0, 38.0));
            if ui.add(primary_cta).clicked() {
                launch_one_click_pair(
                    app,
                    ctx,
                    &snap.mcp_url,
                    "Gemini",
                    "https://gemini.google.com/customize/connectors",
                );
            }

            if hero_ghost_button(ui, "Claude").clicked() {
                launch_one_click_pair(
                    app,
                    ctx,
                    &snap.mcp_url,
                    "Claude",
                    "https://claude.ai/settings/connectors",
                );
            }
            if hero_ghost_button(ui, "ChatGPT").clicked() {
                launch_one_click_pair(
                    app,
                    ctx,
                    &snap.mcp_url,
                    "ChatGPT",
                    "https://chatgpt.com/#settings/Connectors",
                );
            }
        });
    });

    // Live auto-pairing banner (visible only while 90s one-shot window is open)
    if let Some(secs) = snap.pairing_window_secs {
        ui.add_space(space::MD);
        Frame::NONE
            .fill(palette.success_soft)
            .stroke(Stroke::new(1.0_f32, palette.success))
            .corner_radius(CornerRadius::same(12))
            .inner_margin(Margin::symmetric(16, 12))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.label(
                            TextRole::LabelStrong
                                .text(format!("Auto-Pairing Active ({secs}s remaining)"))
                                .color(palette.success),
                        );
                        ui.label(
                            TextRole::BodySmall
                                .text("URL copied! Paste it into your AI app's custom connector dialog — OAuth will approve automatically with no code needed.")
                                .color(palette.text),
                        );
                    });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if secondary_button(ui, palette, "Cancel").clicked() {
                            app.controller.close_pairing_window();
                        }
                    });
                });
            });
    }

    if let BridgePhase::Error(err) = &snap.phase {
        ui.add_space(space::MD);
        alert_banner(ui, palette, &format!("Startup error: {err}"), Tone::Danger);
    } else if let Some(warn) = &snap.warning {
        ui.add_space(space::MD);
        alert_banner(
            ui,
            palette,
            &format!("Tunnel notice: {warn}"),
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
                        TextRole::LabelStrong
                            .text(format!(
                                "{} agent action(s) awaiting your approval",
                                snap.pending_approvals.len()
                            ))
                            .color(palette.warning),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if primary_button(ui, palette, "Review Now").clicked() {
                            app.tab = NavTab::Approvals;
                        }
                    });
                });
            });
    }

    // 3. Responsive KPI Grid (4 columns wide, 2×2 on compact windows)
    ui.add_space(space::LG);
    let enabled_repos = snap.repos.iter().filter(|r| r.enabled).count();
    let connected = snap.sessions.len() + snap.oauth_clients.len();
    let approvals_tone = if snap.pending_approvals.is_empty() {
        Tone::Neutral
    } else {
        Tone::Warning
    };
    if ui.available_width() >= 660.0 {
        ui.columns(4, |cols| {
            stat_tile(
                &mut cols[0],
                palette,
                "MCP TOOLS",
                &snap.tool_count.to_string(),
                Icon::Tools,
                Tone::Primary,
            );
            stat_tile(
                &mut cols[1],
                palette,
                "ACTIVE REPOS",
                &format!("{enabled_repos} / {}", snap.repos.len()),
                Icon::Folder,
                Tone::Success,
            );
            stat_tile(
                &mut cols[2],
                palette,
                "CONNECTED",
                &connected.to_string(),
                Icon::Link,
                Tone::Primary,
            );
            stat_tile(
                &mut cols[3],
                palette,
                "APPROVALS",
                &snap.pending_approvals.len().to_string(),
                Icon::Shield,
                approvals_tone,
            );
        });
    } else {
        ui.columns(2, |cols| {
            stat_tile(
                &mut cols[0],
                palette,
                "MCP TOOLS",
                &snap.tool_count.to_string(),
                Icon::Tools,
                Tone::Primary,
            );
            stat_tile(
                &mut cols[1],
                palette,
                "ACTIVE REPOS",
                &format!("{enabled_repos} / {}", snap.repos.len()),
                Icon::Folder,
                Tone::Success,
            );
        });
        ui.add_space(space::SM);
        ui.columns(2, |cols| {
            stat_tile(
                &mut cols[0],
                palette,
                "CONNECTED",
                &connected.to_string(),
                Icon::Link,
                Tone::Primary,
            );
            stat_tile(
                &mut cols[1],
                palette,
                "APPROVALS",
                &snap.pending_approvals.len().to_string(),
                Icon::Shield,
                approvals_tone,
            );
        });
    }

    // 4. Progressive-disclosure Quick Connect card
    ui.add_space(space::LG);
    quick_connect_card(app, ui, ctx, palette, snap);

    // 5. Recent Activity preview
    ui.add_space(space::LG);
    card(ui, palette, |ui| {
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                section_header(ui, palette, "Recent Activity", None);
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if secondary_button(ui, palette, "View All").clicked() {
                    app.tab = NavTab::Activity;
                }
            });
        });
        ui.add_space(space::SM);
        if snap.recent_audit.is_empty() {
            ui.label(
                TextRole::BodySmall
                    .text("No agent calls yet. Once an AI connects, every file read, edit, test run, and Git command appears here live.")
                    .color(palette.text_muted),
            );
        } else {
            for ev in snap.recent_audit.iter().take(5) {
                audit_row(ui, palette, ev);
                ui.add_space(6.0);
            }
        }
    });
}

fn setup_progress_rail(
    app: &mut LocalForgeApp,
    ui: &mut Ui,
    palette: Palette,
    snap: &BridgeSnapshot,
) {
    let step1_done = !snap.repos.is_empty();
    let step2_done = snap.phase == BridgePhase::Running && snap.mcp_url.starts_with("https://");
    let step3_done = !snap.oauth_clients.is_empty() || !snap.sessions.is_empty();

    Frame::NONE
        .fill(palette.surface)
        .stroke(Stroke::new(1.0_f32, palette.border))
        .corner_radius(CornerRadius::same(12))
        .inner_margin(Margin::symmetric(16, 11))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            if ui.available_width() >= 620.0 {
                ui.columns(3, |cols| {
                    if step_pill(&mut cols[0], palette, 1, "Add a local repo", step1_done).clicked()
                        && !step1_done
                    {
                        app.add_repo.open = true;
                        app.tab = NavTab::Repositories;
                    }
                    let _ = step_pill(&mut cols[1], palette, 2, "HTTPS tunnel active", step2_done);
                    let _ = step_pill(
                        &mut cols[2],
                        palette,
                        3,
                        "Pair Gemini / Claude / ChatGPT",
                        step3_done,
                    );
                });
            } else {
                ui.vertical(|ui| {
                    if step_pill(ui, palette, 1, "Add a local repo", step1_done).clicked()
                        && !step1_done
                    {
                        app.add_repo.open = true;
                        app.tab = NavTab::Repositories;
                    }
                    let _ = step_pill(ui, palette, 2, "HTTPS tunnel active", step2_done);
                    let _ = step_pill(ui, palette, 3, "Pair Gemini / Claude / ChatGPT", step3_done);
                });
            }
        });
}

fn step_pill(ui: &mut Ui, palette: Palette, number: u8, label: &str, done: bool) -> egui::Response {
    ui.horizontal(|ui| {
        let (rect, resp) = ui.allocate_exact_size(Vec2::splat(22.0), Sense::click());
        if done {
            ui.painter()
                .circle_filled(rect.center(), 11.0, palette.success_soft);
            Icon::Check.paint(ui.painter(), rect.center(), 12.0, palette.success);
        } else {
            ui.painter().circle(
                rect.center(),
                10.5,
                palette.surface_sunken,
                Stroke::new(1.0_f32, palette.border_strong),
            );
            ui.painter().text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                number.to_string(),
                TextRole::Caption.font(),
                palette.text_muted,
            );
        }
        let color = if done {
            palette.text_muted
        } else {
            palette.text
        };
        let label_resp = ui.add(
            egui::Label::new(TextRole::BodySmall.text(label).color(color)).sense(Sense::click()),
        );
        resp.union(label_resp)
    })
    .inner
}

#[allow(clippy::too_many_lines)]
fn quick_connect_card(
    app: &mut LocalForgeApp,
    ui: &mut Ui,
    ctx: &egui::Context,
    palette: Palette,
    snap: &BridgeSnapshot,
) {
    card(ui, palette, |ui| {
        let narrow = ui.available_width() < 640.0;
        if narrow {
            section_header(
                ui,
                palette,
                "Credentials & Client Config",
                Some("Copy your Pairing Code, Bearer Token, or ready-to-paste JSON snippet."),
            );
            ui.add_space(space::SM);
            let _ = segmented_control(
                ui,
                palette,
                &mut app.connect_tab,
                &[
                    (ConnectTab::WebChat, "Web Chat"),
                    (ConnectTab::CliHttp, "CLI / IDE"),
                    (ConnectTab::Stdio, "Local stdio"),
                ],
            );
        } else {
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    section_header(
                        ui,
                        palette,
                        "Credentials & Client Config",
                        Some(
                            "Copy your Pairing Code, Bearer Token, or ready-to-paste JSON snippet.",
                        ),
                    );
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let _ = segmented_control(
                        ui,
                        palette,
                        &mut app.connect_tab,
                        &[
                            (ConnectTab::WebChat, "Web Chat"),
                            (ConnectTab::CliHttp, "CLI / IDE"),
                            (ConnectTab::Stdio, "Local stdio"),
                        ],
                    );
                });
            });
        }

        ui.add_space(space::MD);

        match app.connect_tab {
            ConnectTab::WebChat => {
                let mut rotated = false;
                if copy_well_with_actions(
                    ui,
                    palette,
                    "Fallback OAuth Pairing Code (if not using 1-Click Auto-Pairing)",
                    &snap.pairing_code,
                    &snap.pairing_code,
                    |ui| {
                        if secondary_button(ui, palette, "Rotate").clicked() {
                            rotated = true;
                        }
                    },
                ) {
                    app.show_toast("Copied Pairing Code", Tone::Success);
                }
                if rotated {
                    let _ = app.controller.rotate_pairing_code();
                    app.show_toast("Rotated pairing code", Tone::Primary);
                }

                ui.add_space(space::SM);
                let toggle_text = if app.show_manual_oauth {
                    "Hide Manual OAuth Client ID & Secret"
                } else {
                    "Show Manual OAuth Client ID & Secret"
                };
                if secondary_button(ui, palette, toggle_text).clicked() {
                    app.show_manual_oauth = !app.show_manual_oauth;
                }
                if app.show_manual_oauth {
                    ui.add_space(space::SM);
                    if ui.available_width() >= 600.0 {
                        ui.columns(2, |cols| {
                            if copy_well(
                                &mut cols[0],
                                palette,
                                "OAuth Client ID",
                                &snap.manual_client_id,
                                &snap.manual_client_id,
                            ) {
                                app.show_toast("Copied OAuth Client ID", Tone::Success);
                            }
                            if copy_well(
                                &mut cols[1],
                                palette,
                                "OAuth Client Secret",
                                &snap.manual_client_secret,
                                &snap.manual_client_secret,
                            ) {
                                app.show_toast("Copied OAuth Client Secret", Tone::Success);
                            }
                        });
                    } else {
                        if copy_well(
                            ui,
                            palette,
                            "OAuth Client ID",
                            &snap.manual_client_id,
                            &snap.manual_client_id,
                        ) {
                            app.show_toast("Copied OAuth Client ID", Tone::Success);
                        }
                        ui.add_space(space::SM);
                        if copy_well(
                            ui,
                            palette,
                            "OAuth Client Secret",
                            &snap.manual_client_secret,
                            &snap.manual_client_secret,
                        ) {
                            app.show_toast("Copied OAuth Client Secret", Tone::Success);
                        }
                    }
                }
            }
            ConnectTab::CliHttp => {
                let snippet = format!(
                    "{{\n  \"mcpServers\": {{\n    \"localforge\": {{\n      \"httpUrl\": \"{}\",\n      \"headers\": {{\n        \"Authorization\": \"Bearer {}\"\n      }}\n    }}\n  }}\n}}",
                    snap.mcp_url, snap.bearer_token
                );
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        TextRole::BodySmall
                            .text("For Gemini CLI (~/.gemini/settings.json), Cursor, or VS Code:")
                            .color(palette.text_muted),
                    );
                    if primary_button(ui, palette, "Copy JSON Config").clicked() {
                        ctx.copy_text(snippet.clone());
                        app.show_toast("Copied HTTP MCP JSON config", Tone::Success);
                    }
                });
                ui.add_space(space::SM);
                let display_tok = if app.reveal_token {
                    snap.bearer_token.as_str()
                } else {
                    "••••••••••••••••••••••••••••••••"
                };
                let mut toggle_reveal = false;
                let mut rotate_tok = false;
                let reveal_label = if app.reveal_token { "Hide" } else { "Reveal" };
                if copy_well_with_actions(
                    ui,
                    palette,
                    "Bearer Access Token",
                    display_tok,
                    &snap.bearer_token,
                    |ui| {
                        if danger_button(ui, palette, "Rotate").clicked() {
                            rotate_tok = true;
                        }
                        if secondary_button(ui, palette, reveal_label).clicked() {
                            toggle_reveal = true;
                        }
                    },
                ) {
                    app.show_toast("Copied Bearer Token", Tone::Success);
                }
                if toggle_reveal {
                    app.reveal_token = !app.reveal_token;
                }
                if rotate_tok {
                    match app.controller.rotate_bearer_token() {
                        Ok(_) => app.show_toast("Rotated Bearer token", Tone::Warning),
                        Err(e) => app.show_toast(e.to_string(), Tone::Danger),
                    }
                }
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
                        TextRole::BodySmall
                            .text("Zero-port local stdio configuration for desktop/IDE agents:")
                            .color(palette.text_muted),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if primary_button(ui, palette, "Copy stdio JSON").clicked() {
                            ctx.copy_text(snippet.clone());
                            app.show_toast("Copied stdio JSON config", Tone::Success);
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
                        ui.label(TextRole::MonoSmall.text(&snippet).color(palette.text));
                    });
            }
        }
    });
}

fn launch_one_click_pair(
    app: &mut LocalForgeApp,
    ctx: &egui::Context,
    mcp_url: &str,
    provider_name: &str,
    provider_url: &str,
) {
    ctx.copy_text(mcp_url.to_owned());
    app.controller.open_pairing_window(90);
    ctx.open_url(egui::OpenUrl::new_tab(provider_url));
    app.show_toast(
        format!("URL copied & 90s Auto-Pairing opened — paste into {provider_name}!"),
        Tone::Success,
    );
}

/// Renders the **Approvals** tab for live human-in-the-loop mutation review.
pub fn approvals(app: &mut LocalForgeApp, ui: &mut Ui, palette: Palette, snap: &BridgeSnapshot) {
    page_header(
        ui,
        palette,
        "Pending Agent Approvals",
        "Review and approve or deny mutating agent tool calls in real time.",
    );
    ui.add_space(space::LG);

    if snap.pending_approvals.is_empty() {
        empty_state(
            ui,
            palette,
            Icon::Shield,
            "No pending approvals",
            "Turn on 'Approve Writes' on any repository to review file edits, commits, and PRs here before they run.",
            |ui| {
                if secondary_button(ui, palette, "Manage Repositories").clicked() {
                    app.tab = NavTab::Repositories;
                }
            },
        );
        return;
    }

    for item in &snap.pending_approvals {
        card(ui, palette, |ui| {
            ui.horizontal(|ui| {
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
            ui.add_space(space::SM);
            Frame::NONE
                .fill(palette.surface_sunken)
                .stroke(Stroke::new(1.0_f32, palette.border))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(Margin::symmetric(12, 9))
                .show(ui, |ui| {
                    ui.label(
                        TextRole::MonoSmall
                            .text(if item.summary.is_empty() {
                                "(no arguments)"
                            } else {
                                &item.summary
                            })
                            .color(palette.text),
                    );
                });
        });
        ui.add_space(space::SM);
    }
}

/// Renders the **Repositories** tab with progressive-disclosure Add drawer,
/// 1-click segmented tier selector, and smooth animated switches.
#[allow(clippy::too_many_lines)]
pub fn repositories(app: &mut LocalForgeApp, ui: &mut Ui, palette: Palette, snap: &BridgeSnapshot) {
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            page_header(
                ui,
                palette,
                "Repositories",
                "Sandboxed local folders exposed to connected agents. Changes apply instantly.",
            );
        });
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let label = if app.add_repo.open {
                "Close Form"
            } else {
                "+ Add Repository"
            };
            let clicked = if app.add_repo.open {
                secondary_button(ui, palette, label).clicked()
            } else {
                primary_button(ui, palette, label).clicked()
            };
            if clicked {
                app.add_repo.open = !app.add_repo.open;
            }
        });
    });

    ui.add_space(space::LG);

    if app.add_repo.open {
        card(ui, palette, |ui| {
            section_header(
                ui,
                palette,
                "Register Local Repository",
                Some("Pick a folder on your machine and set its permission boundary."),
            );
            ui.add_space(space::MD);

            ui.label(
                TextRole::Caption
                    .text("FOLDER PATH")
                    .color(palette.text_faint),
            );
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut app.add_repo.path)
                        .hint_text("D:\\projects\\my-app")
                        .desired_width((ui.available_width() - 108.0).max(200.0)),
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

            ui.add_space(space::MD);
            ui.columns(2, |cols| {
                cols[0].label(TextRole::Caption.text("ALIAS").color(palette.text_faint));
                cols[0].add_space(4.0);
                cols[0].add(
                    egui::TextEdit::singleline(&mut app.add_repo.name)
                        .hint_text("my-app")
                        .desired_width(cols[0].available_width() - 8.0),
                );

                cols[1].label(
                    TextRole::Caption
                        .text("PERMISSION TIER")
                        .color(palette.text_faint),
                );
                cols[1].add_space(4.0);
                let _ = segmented_control(
                    &mut cols[1],
                    palette,
                    &mut app.add_repo.tier,
                    &[
                        (PermissionTier::ReadOnly, "Read-Only"),
                        (PermissionTier::Dev, "Dev"),
                        (PermissionTier::Full, "Full"),
                    ],
                );
            });

            ui.add_space(space::SM);
            let tier_help = match app.add_repo.tier {
                PermissionTier::ReadOnly => {
                    "Read-Only: inspect files, search code, git status/diff/log, read GitHub PRs & issues."
                }
                PermissionTier::Dev => {
                    "Dev: read + surgical file edits, run tests, local git branches/commits (blocks push & PR creation)."
                }
                PermissionTier::Full => {
                    "Full: complete engineering access including allowlisted commands, git push, and creating GitHub PRs/issues."
                }
            };
            ui.label(
                TextRole::BodySmall
                    .text(tier_help)
                    .color(palette.text_muted),
            );

            ui.add_space(space::MD);
            ui.horizontal(|ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut app.add_repo.description)
                        .hint_text("Optional short description shown to agents")
                        .desired_width((ui.available_width() - 140.0).max(200.0)),
                );
                if primary_button(ui, palette, "Add Repository").clicked() {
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
                            app.add_repo.open = false;
                            app.show_toast(format!("Added repository '{alias}'"), Tone::Success);
                        }
                        Err(err) => app.show_toast(err.to_string(), Tone::Danger),
                    }
                }
            });
        });
        ui.add_space(space::LG);
    }

    if snap.repos.is_empty() {
        empty_state(
            ui,
            palette,
            Icon::Folder,
            "No repositories registered yet",
            "Add your first local code folder so connected cloud agents can inspect code, run tests, and work with Git.",
            |ui| {
                if primary_button(ui, palette, "Browse & Add Folder…").clicked()
                    && let Some(folder) = rfd::FileDialog::new().pick_folder()
                {
                    let alias = derive_alias(&folder);
                    match app
                        .controller
                        .add_repo(alias.clone(), folder, PermissionTier::Dev, None)
                    {
                        Ok(_) => {
                            app.show_toast(format!("Added '{alias}' (dev tier)"), Tone::Success);
                        }
                        Err(err) => app.show_toast(err.to_string(), Tone::Danger),
                    }
                }
            },
        );
        return;
    }

    for repo in &snap.repos {
        card(ui, palette, |ui| {
            let narrow = ui.available_width() < 600.0;
            // Top row: Icon tile + alias + path; segmented tier right-aligned or stacked when narrow
            ui.horizontal(|ui| {
                let (icon_rect, _) = ui.allocate_exact_size(Vec2::splat(38.0), Sense::hover());
                ui.painter().rect_filled(
                    icon_rect,
                    CornerRadius::same(10),
                    if repo.enabled {
                        palette.primary_soft
                    } else {
                        palette.surface_sunken
                    },
                );
                Icon::Folder.paint(
                    ui.painter(),
                    icon_rect.center(),
                    18.0,
                    if repo.enabled {
                        palette.primary
                    } else {
                        palette.text_faint
                    },
                );
                ui.add_space(6.0);

                ui.vertical(|ui| {
                    ui.horizontal(|ui| {
                        ui.label(TextRole::Section.text(&repo.name).color(palette.text));
                        if !repo.enabled {
                            status_chip(ui, palette, "PAUSED", Tone::Danger);
                        }
                    });
                    ui.add(
                        egui::Label::new(
                            TextRole::MonoSmall
                                .text(clean_display_path(&repo.path))
                                .color(palette.text_muted),
                        )
                        .wrap(),
                    );
                });

                if !narrow {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let mut tier = repo.tier;
                        if segmented_control(
                            ui,
                            palette,
                            &mut tier,
                            &[
                                (PermissionTier::ReadOnly, "Read-Only"),
                                (PermissionTier::Dev, "Dev"),
                                (PermissionTier::Full, "Full"),
                            ],
                        ) {
                            let _ = app.controller.update_repo(
                                &repo.name,
                                None,
                                Some(tier),
                                None,
                                None,
                            );
                            app.show_toast(format!("{} -> {tier}", repo.name), Tone::Primary);
                        }
                    });
                }
            });

            if narrow {
                ui.add_space(space::SM);
                let mut tier = repo.tier;
                if segmented_control(
                    ui,
                    palette,
                    &mut tier,
                    &[
                        (PermissionTier::ReadOnly, "Read-Only"),
                        (PermissionTier::Dev, "Dev"),
                        (PermissionTier::Full, "Full"),
                    ],
                ) {
                    let _ = app
                        .controller
                        .update_repo(&repo.name, None, Some(tier), None, None);
                    app.show_toast(format!("{} -> {tier}", repo.name), Tone::Primary);
                }
            }

            ui.add_space(space::MD);
            divider(ui, palette);
            ui.add_space(space::SM);

            // Bottom row: smooth animated toggle switches + quiet Remove button
            ui.horizontal(|ui| {
                let mut enabled = repo.enabled;
                if toggle_switch(ui, palette, &mut enabled).changed() {
                    let _ = app
                        .controller
                        .update_repo(&repo.name, Some(enabled), None, None, None);
                }
                ui.label(TextRole::BodySmall.text("Enabled").color(palette.text));
                ui.add_space(space::LG);

                let mut protect_env = repo.protect_env_files;
                if toggle_switch(ui, palette, &mut protect_env).changed() {
                    let _ =
                        app.controller
                            .update_repo(&repo.name, None, None, Some(protect_env), None);
                }
                ui.label(TextRole::BodySmall.text("Protect .env").color(palette.text));
                ui.add_space(space::LG);

                let mut require_approval = repo.require_approval;
                if toggle_switch(ui, palette, &mut require_approval).changed() {
                    let _ = app.controller.update_repo(
                        &repo.name,
                        None,
                        None,
                        None,
                        Some(require_approval),
                    );
                }
                ui.label(
                    TextRole::BodySmall
                        .text("Approve Writes")
                        .color(palette.text),
                );

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if danger_button(ui, palette, "Remove").clicked() {
                        match app.controller.remove_repo(&repo.name) {
                            Ok(()) => {
                                app.show_toast(format!("Removed '{}'", repo.name), Tone::Warning);
                            }
                            Err(e) => app.show_toast(e.to_string(), Tone::Danger),
                        }
                    }
                });
            });
        });
        ui.add_space(space::MD);
    }
}

/// Renders the **Activity** tab with segmented outcome filters and live search.
pub fn activity(app: &mut LocalForgeApp, ui: &mut Ui, palette: Palette, snap: &BridgeSnapshot) {
    page_header(
        ui,
        palette,
        "Agent Activity",
        "Real-time audit log of every tool call, resource read, and OAuth event.",
    );
    ui.add_space(space::LG);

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
                    .desired_width(250.0),
            );
        });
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

    for ev in filtered {
        audit_row(ui, palette, ev);
        ui.add_space(6.0);
    }
}

/// Renders the **Clients & Auth** tab for active MCP sessions and OAuth 2.1 clients.
#[allow(clippy::too_many_lines)]
pub fn clients(app: &mut LocalForgeApp, ui: &mut Ui, palette: Palette, snap: &BridgeSnapshot) {
    page_header(
        ui,
        palette,
        "Clients & Authorization",
        "View and immediately revoke connected cloud AI clients or active MCP sessions.",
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
                    .corner_radius(CornerRadius::same(10))
                    .inner_margin(Margin::symmetric(14, 10))
                    .show(ui, |ui| {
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
                    .corner_radius(CornerRadius::same(10))
                    .inner_margin(Margin::symmetric(14, 10))
                    .show(ui, |ui| {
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

/// Renders the **Settings & Doctor** tab with Apple/Linear-style grouped setting rows.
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
                        .desired_width(260.0),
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
                            .desired_width(260.0),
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

        setting_row(
            ui,
            palette,
            "Ports & Command Timeout",
            "MCP listener port, Dashboard port, and max test/command timeout (seconds).",
            |ui| {
                ui.horizontal(|ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut app.settings.timeout_secs)
                            .desired_width(56.0),
                    );
                    ui.label(TextRole::Caption.text("SEC").color(palette.text_faint));
                    ui.add_space(6.0);
                    ui.add(
                        egui::TextEdit::singleline(&mut app.settings.dashboard_port)
                            .desired_width(58.0),
                    );
                    ui.label(TextRole::Caption.text("DASH").color(palette.text_faint));
                    ui.add_space(6.0);
                    ui.add(
                        egui::TextEdit::singleline(&mut app.settings.mcp_port).desired_width(58.0),
                    );
                    ui.label(TextRole::Caption.text("MCP").color(palette.text_faint));
                });
            },
        );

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

    ui.add_space(space::LG);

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
            for (idx, check) in checks.iter().enumerate() {
                if idx > 0 {
                    ui.add_space(6.0);
                    divider(ui, palette);
                    ui.add_space(6.0);
                }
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
    });
}

fn alert_banner(ui: &mut Ui, palette: Palette, message: &str, tone: Tone) {
    let (fg, bg) = tone.colors(palette);
    Frame::NONE
        .fill(bg)
        .stroke(Stroke::new(1.0_f32, fg.gamma_multiply(0.5)))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::symmetric(14, 10))
        .show(ui, |ui| {
            ui.label(TextRole::BodySmall.text(message).color(fg));
        });
}

fn audit_row(ui: &mut Ui, palette: Palette, ev: &localforge_core::AuditEvent) {
    let (tone, label) = match ev.outcome {
        AuditOutcome::Success => (Tone::Success, "OK"),
        AuditOutcome::Denied => (Tone::Warning, "DENIED"),
        AuditOutcome::Error => (Tone::Danger, "ERROR"),
    };
    let (accent, _) = tone.colors(palette);

    let resp = Frame::NONE
        .fill(palette.surface)
        .stroke(Stroke::new(1.0_f32, palette.border))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin {
            left: 16,
            right: 14,
            top: 10,
            bottom: 10,
        })
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                let heading = ev
                    .repo
                    .as_deref()
                    .map_or_else(|| ev.action.clone(), |r| format!("{}  [{}]", ev.action, r));
                ui.label(TextRole::Mono.text(heading).color(palette.text));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    status_chip(
                        ui,
                        palette,
                        &format!("{label} · {}ms", ev.duration_ms),
                        tone,
                    );
                    ui.label(
                        TextRole::Caption
                            .text(format!(
                                "{} · {}",
                                ev.actor,
                                ev.timestamp.format("%H:%M:%S")
                            ))
                            .color(palette.text_faint),
                    );
                });
            });
            if !ev.summary.is_empty() {
                ui.add_space(3.0);
                ui.label(
                    TextRole::MonoSmall
                        .text(&ev.summary)
                        .color(palette.text_muted),
                );
            }
        });

    // Crisp 3px left semantic accent rail
    let r = resp.response.rect;
    let rail = egui::Rect::from_min_size(
        pos2(r.left() + 1.0, r.top() + 7.0),
        vec2(3.0, (r.height() - 14.0).max(4.0)),
    );
    ui.painter()
        .rect_filled(rail, CornerRadius::same(2), accent);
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
    let trimmed = cleaned.trim_start_matches(['.', '-']);
    if trimmed.is_empty() {
        "repo".to_owned()
    } else {
        trimmed.to_owned()
    }
}
