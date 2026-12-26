//! Playbook-engineered desktop screens implementing chromatic restraint,
//! exact edge alignment, concentric curvature, progressive disclosure,
//! responsive multi-breakpoint layouts, and a Master-Detail Activity Inspector.

use std::path::{Path, PathBuf};

use egui::{
    Align, Color32, ComboBox, CornerRadius, CursorIcon, Frame, Layout, Margin, Rect, Response,
    Sense, Stroke, Ui, Vec2, pos2, vec2,
};
use localforge_core::{ApprovalDecision, AuditEvent, AuditOutcome, PermissionTier, TunnelKind};
use localforge_server::{BridgePhase, BridgeSnapshot};
use localforge_ui::{
    ACCENT_CTA, Icon, ON_ACCENT_CTA, ON_GRADIENT, Palette, TextRole, Tone, card, copy_well,
    copy_well_with_actions, danger_button, divider, empty_state, hero_card, hero_ghost_button,
    page_header, primary_button, radius, secondary_button, section_header, segmented_control,
    setting_row, space, stat_tile, status_chip, status_dot, toggle_switch,
};

use crate::app::{AuditFilter, ConnectTab, LocalForgeApp, NavTab};

/// Renders the **Overview** screen: adaptive setup rail, true-curved brand-gradient
/// hero card, responsive 4-column Bento KPI strip, progressive Quick Connect card,
/// and clickable Recent Activity preview.
#[allow(clippy::too_many_lines)]
pub fn overview(
    app: &mut LocalForgeApp,
    ui: &mut Ui,
    ctx: &egui::Context,
    palette: Palette,
    snap: &BridgeSnapshot,
) {
    // 1. Adaptive 3-step setup rail (auto-collapses to a calm emerald summary pill once complete)
    setup_progress_rail(app, ui, palette, snap);
    ui.add_space(space::MD);

    // 2. Single primary focal point: Hero Connection Card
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

        // Concentric frosted URL well inside the hero card (stacks cleanly below 440pt)
        Frame::NONE
            .fill(Color32::from_rgba_unmultiplied(6, 17, 28, 110))
            .stroke(Stroke::new(1.0_f32, ON_GRADIENT.gamma_multiply(0.22)))
            .corner_radius(CornerRadius::same(radius::WELL))
            .inner_margin(Margin::symmetric(14, 10))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                if ui.available_width() < 440.0 {
                    ui.vertical(|ui| {
                        ui.add(
                            egui::Label::new(TextRole::Mono.text(&snap.mcp_url).color(ON_GRADIENT))
                                .wrap(),
                        );
                        ui.add_space(space::SM);
                        if hero_copy_chip(ui).clicked() {
                            ctx.copy_text(snap.mcp_url.clone());
                            app.show_toast("Copied MCP Endpoint URL", Tone::Success);
                        }
                    });
                } else {
                    ui.horizontal(|ui| {
                        let url_w = (ui.available_width() - 96.0).max(160.0);
                        ui.vertical(|ui| {
                            ui.set_max_width(url_w);
                            ui.add(
                                egui::Label::new(
                                    TextRole::Mono.text(&snap.mcp_url).color(ON_GRADIENT),
                                )
                                .wrap(),
                            );
                        });
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if hero_copy_chip(ui).clicked() {
                                ctx.copy_text(snap.mcp_url.clone());
                                app.show_toast("Copied MCP Endpoint URL", Tone::Success);
                            }
                        });
                    });
                }
            });

        ui.add_space(space::MD);
        // Von Restorff Isolation: ONE solid high-contrast CTA + quiet ghost alternates
        ui.horizontal_wrapped(|ui| {
            let primary_cta = egui::Button::new(
                TextRole::LabelStrong
                    .text("Connect to Gemini")
                    .color(ON_ACCENT_CTA),
            )
            .fill(ACCENT_CTA)
            .stroke(Stroke::NONE)
            .corner_radius(CornerRadius::same(radius::WELL))
            .min_size(vec2(0.0, 38.0));
            if ui
                .add(primary_cta)
                .on_hover_cursor(CursorIcon::PointingHand)
                .clicked()
            {
                app.launch_one_click_pair(
                    ctx,
                    &snap.mcp_url,
                    "Gemini",
                    "https://gemini.google.com/customize/connectors",
                );
            }

            if hero_ghost_button(ui, "Claude").clicked() {
                app.launch_one_click_pair(
                    ctx,
                    &snap.mcp_url,
                    "Claude",
                    "https://claude.ai/settings/connectors",
                );
            }
            if hero_ghost_button(ui, "ChatGPT").clicked() {
                app.launch_one_click_pair(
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
            .corner_radius(CornerRadius::same(radius::CARD - 2))
            .inner_margin(Margin::symmetric(16, 12))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.label(
                            TextRole::LabelStrong
                                .text(format!("Auto-Pairing Active ({secs}s remaining)"))
                                .color(palette.success),
                        );
                        ui.add(
                            egui::Label::new(
                                TextRole::BodySmall
                                    .text("URL copied! Paste it into your AI app's custom connector dialog — OAuth approves automatically.")
                                    .color(palette.text),
                            )
                            .wrap(),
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
            .corner_radius(CornerRadius::same(radius::CARD - 2))
            .inner_margin(Margin::symmetric(16, 12))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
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

    // 3. Responsive Bento KPI Strip (4 columns wide, 2×2 on compact windows)
    ui.add_space(space::CARD_GAP);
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

    // 4. Progressive-disclosure Quick Connect card (exact same width as Hero & KPIs)
    ui.add_space(space::CARD_GAP);
    quick_connect_card(app, ui, ctx, palette, snap);

    // 5. Recent Activity Pulse (clicking any event jumps straight into the Inspector)
    ui.add_space(space::CARD_GAP);
    card(ui, palette, |ui| {
        if ui.available_width() < 520.0 {
            section_header(
                ui,
                palette,
                "Recent Activity",
                Some("Click any event to open its structured detail inspector."),
            );
            ui.add_space(space::SM);
            if secondary_button(ui, palette, "View All").clicked() {
                app.tab = NavTab::Activity;
            }
        } else {
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.set_max_width((ui.available_width() - 104.0).max(160.0));
                    section_header(
                        ui,
                        palette,
                        "Recent Activity",
                        Some("Click any event to open its structured detail inspector."),
                    );
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if secondary_button(ui, palette, "View All").clicked() {
                        app.tab = NavTab::Activity;
                    }
                });
            });
        }
        ui.add_space(space::MD);
        if snap.recent_audit.is_empty() {
            ui.label(
                TextRole::BodySmall
                    .text("No agent calls yet. Once an AI connects, every file read, edit, test run, and Git command appears here live.")
                    .color(palette.text_muted),
            );
        } else {
            for ev in snap.recent_audit.iter().take(5) {
                if audit_row(ui, palette, ev, false).clicked() {
                    app.selected_audit_id = Some(ev.id.to_string());
                    app.tab = NavTab::Activity;
                }
                ui.add_space(6.0);
            }
        }
    });
}

fn hero_copy_chip(ui: &mut Ui) -> Response {
    let btn = egui::Button::new(TextRole::Caption.text("Copy URL").color(ON_GRADIENT))
        .fill(Color32::from_rgba_unmultiplied(255, 255, 255, 30))
        .stroke(Stroke::NONE)
        .corner_radius(CornerRadius::same(radius::SEGMENT))
        .min_size(vec2(0.0, 26.0));
    ui.add(btn).on_hover_cursor(CursorIcon::PointingHand)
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

    if step1_done && step2_done && step3_done {
        Frame::NONE
            .fill(palette.success_soft)
            .stroke(Stroke::new(1.0_f32, palette.success.gamma_multiply(0.45)))
            .corner_radius(CornerRadius::same(radius::CARD - 2))
            .inner_margin(Margin::symmetric(16, 10))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    let (r, _) = ui.allocate_exact_size(Vec2::splat(18.0), Sense::hover());
                    Icon::Check.paint(ui.painter(), r.center(), 13.0, palette.success);
                    ui.label(
                        TextRole::BodySmall
                            .text("All systems connected — repository sandboxed, HTTPS tunnel live, and cloud client paired.")
                            .color(palette.success),
                    );
                });
            });
        return;
    }

    Frame::NONE
        .fill(palette.surface)
        .stroke(Stroke::new(1.0_f32, palette.border))
        .corner_radius(CornerRadius::same(radius::CARD - 2))
        .inner_margin(Margin::symmetric(16, 11))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            if ui.available_width() >= 620.0 {
                ui.columns(3, |cols| {
                    if step_pill(
                        &mut cols[0],
                        palette,
                        1,
                        "Add a local repo",
                        step1_done,
                        !step1_done,
                    )
                    .clicked()
                        && !step1_done
                    {
                        app.add_repo.open = true;
                        app.tab = NavTab::Repositories;
                    }
                    let _ = step_pill(
                        &mut cols[1],
                        palette,
                        2,
                        "HTTPS tunnel active",
                        step2_done,
                        false,
                    );
                    let _ = step_pill(
                        &mut cols[2],
                        palette,
                        3,
                        "Pair Gemini / Claude / ChatGPT",
                        step3_done,
                        false,
                    );
                });
            } else {
                ui.vertical(|ui| {
                    if step_pill(ui, palette, 1, "Add a local repo", step1_done, !step1_done)
                        .clicked()
                        && !step1_done
                    {
                        app.add_repo.open = true;
                        app.tab = NavTab::Repositories;
                    }
                    let _ = step_pill(ui, palette, 2, "HTTPS tunnel active", step2_done, false);
                    let _ = step_pill(
                        ui,
                        palette,
                        3,
                        "Pair Gemini / Claude / ChatGPT",
                        step3_done,
                        false,
                    );
                });
            }
        });
}

fn step_pill(
    ui: &mut Ui,
    palette: Palette,
    number: u8,
    label: &str,
    done: bool,
    interactive: bool,
) -> Response {
    let desired = vec2(ui.available_width(), 26.0);
    let sense = if interactive {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, resp) = ui.allocate_exact_size(desired, sense);
    let resp = if interactive {
        resp.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        resp
    };

    let painter = ui.painter();
    let circle_center = pos2(rect.left() + 11.0, rect.center().y);
    if done {
        painter.circle_filled(circle_center, 10.5, palette.success_soft);
        Icon::Check.paint(painter, circle_center, 11.5, palette.success);
    } else {
        painter.circle(
            circle_center,
            10.0,
            palette.surface_sunken,
            Stroke::new(1.0_f32, palette.border_strong),
        );
        painter.text(
            circle_center,
            egui::Align2::CENTER_CENTER,
            number.to_string(),
            TextRole::Caption.font(),
            palette.text_muted,
        );
    }

    let text_color = if done {
        palette.text_muted
    } else {
        palette.text
    };
    painter.text(
        pos2(rect.left() + 29.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        label,
        TextRole::BodySmall.font(),
        text_color,
    );
    resp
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
                        if secondary_button(ui, palette, reveal_label).clicked() {
                            toggle_reveal = true;
                        }
                        if danger_button(ui, palette, "Rotate").clicked() {
                            rotate_tok = true;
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
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        TextRole::BodySmall
                            .text("Zero-port local stdio configuration for desktop/IDE agents:")
                            .color(palette.text_muted),
                    );
                    if primary_button(ui, palette, "Copy stdio JSON").clicked() {
                        ctx.copy_text(snippet.clone());
                        app.show_toast("Copied stdio JSON config", Tone::Success);
                    }
                });
                ui.add_space(space::SM);
                Frame::NONE
                    .fill(palette.surface_sunken)
                    .stroke(Stroke::new(1.0_f32, palette.border))
                    .corner_radius(CornerRadius::same(radius::WELL))
                    .inner_margin(Margin::same(12))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.add(
                            egui::Label::new(
                                TextRole::MonoSmall.text(&snippet).color(palette.text),
                            )
                            .wrap(),
                        );
                    });
            }
        }
    });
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
            ui.add_space(space::MD);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if primary_button(ui, palette, "Approve").clicked() {
                    if app
                        .controller
                        .resolve_approval(item.id, ApprovalDecision::Approve)
                    {
                        app.show_toast(format!("Approved {}", item.tool), Tone::Success);
                    } else {
                        app.show_toast("Approval already resolved or expired", Tone::Warning);
                    }
                }
                ui.add_space(space::SM);
                if danger_button(ui, palette, "Deny").clicked() {
                    if app
                        .controller
                        .resolve_approval(item.id, ApprovalDecision::Deny)
                    {
                        app.show_toast(format!("Denied {}", item.tool), Tone::Danger);
                    } else {
                        app.show_toast("Approval already resolved or expired", Tone::Warning);
                    }
                }
            });
        });
        ui.add_space(space::SM);
    }
}

/// Renders the **Repositories** tab with progressive-disclosure Add drawer,
/// 1-click segmented tier selector, and smooth animated safety switches.
#[allow(clippy::too_many_lines)]
pub fn repositories(app: &mut LocalForgeApp, ui: &mut Ui, palette: Palette, snap: &BridgeSnapshot) {
    if ui.available_width() < 560.0 {
        page_header(
            ui,
            palette,
            "Repositories",
            "Sandboxed local folders exposed to connected agents. Changes apply instantly.",
        );
        ui.add_space(space::SM);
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
    } else {
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.set_max_width((ui.available_width() - 168.0).max(200.0));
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
    }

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
                let path_w = (ui.available_width() - 108.0).max(160.0);
                ui.add(
                    egui::TextEdit::singleline(&mut app.add_repo.path)
                        .hint_text("D:\\projects\\my-app")
                        .desired_width(path_w),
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
            if ui.available_width() >= 520.0 {
                ui.columns(2, |cols| {
                    cols[0].label(TextRole::Caption.text("ALIAS").color(palette.text_faint));
                    cols[0].add_space(4.0);
                    cols[0].add(
                        egui::TextEdit::singleline(&mut app.add_repo.name)
                            .hint_text("my-app")
                            .desired_width((cols[0].available_width() - 8.0).max(120.0)),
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
            } else {
                ui.label(TextRole::Caption.text("ALIAS").color(palette.text_faint));
                ui.add_space(4.0);
                ui.add(
                    egui::TextEdit::singleline(&mut app.add_repo.name)
                        .hint_text("my-app")
                        .desired_width(ui.available_width()),
                );
                ui.add_space(space::SM);
                ui.label(
                    TextRole::Caption
                        .text("PERMISSION TIER")
                        .color(palette.text_faint),
                );
                ui.add_space(4.0);
                let _ = segmented_control(
                    ui,
                    palette,
                    &mut app.add_repo.tier,
                    &[
                        (PermissionTier::ReadOnly, "Read-Only"),
                        (PermissionTier::Dev, "Dev"),
                        (PermissionTier::Full, "Full"),
                    ],
                );
            }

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
            ui.add(
                egui::Label::new(
                    TextRole::BodySmall
                        .text(tier_help)
                        .color(palette.text_muted),
                )
                .wrap(),
            );

            ui.add_space(space::MD);
            ui.horizontal(|ui| {
                let desc_w = (ui.available_width() - 144.0).max(160.0);
                ui.add(
                    egui::TextEdit::singleline(&mut app.add_repo.description)
                        .hint_text("Optional short description shown to agents")
                        .desired_width(desc_w),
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
        ui.add_space(space::CARD_GAP);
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
            ui.horizontal(|ui| {
                let (icon_rect, _) = ui.allocate_exact_size(Vec2::splat(38.0), Sense::hover());
                ui.painter().rect_filled(
                    icon_rect,
                    CornerRadius::same(radius::WELL),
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
                            match app.controller.update_repo(
                                &repo.name,
                                None,
                                Some(tier),
                                None,
                                None,
                            ) {
                                Ok(_) => app
                                    .show_toast(format!("{} -> {tier}", repo.name), Tone::Primary),
                                Err(err) => app.show_toast(
                                    format!("Failed updating tier: {err}"),
                                    Tone::Danger,
                                ),
                            }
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
                    match app
                        .controller
                        .update_repo(&repo.name, None, Some(tier), None, None)
                    {
                        Ok(_) => app.show_toast(format!("{} -> {tier}", repo.name), Tone::Primary),
                        Err(err) => {
                            app.show_toast(format!("Failed updating tier: {err}"), Tone::Danger);
                        }
                    }
                }
            }

            ui.add_space(space::MD);
            divider(ui, palette);
            ui.add_space(space::SM);

            let switches_narrow = ui.available_width() < 560.0;
            if switches_narrow {
                ui.horizontal_wrapped(|ui| {
                    repo_safety_switches(app, ui, palette, repo);
                });
                ui.add_space(space::SM);
                if danger_button(ui, palette, "Remove").clicked() {
                    remove_repo_with_toast(app, &repo.name);
                }
            } else {
                ui.horizontal(|ui| {
                    repo_safety_switches(app, ui, palette, repo);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if danger_button(ui, palette, "Remove").clicked() {
                            remove_repo_with_toast(app, &repo.name);
                        }
                    });
                });
            }
        });
        ui.add_space(space::MD);
    }
}

fn repo_safety_switches(
    app: &mut LocalForgeApp,
    ui: &mut Ui,
    palette: Palette,
    repo: &localforge_core::RepositoryConfig,
) {
    let mut enabled = repo.enabled;
    if toggle_switch(ui, palette, &mut enabled).changed()
        && let Err(err) = app
            .controller
            .update_repo(&repo.name, Some(enabled), None, None, None)
    {
        app.show_toast(format!("Failed saving repo state: {err}"), Tone::Danger);
    }
    ui.label(TextRole::BodySmall.text("Enabled").color(palette.text));
    ui.add_space(space::MD);

    let mut protect_env = repo.protect_env_files;
    if toggle_switch(ui, palette, &mut protect_env).changed()
        && let Err(err) =
            app.controller
                .update_repo(&repo.name, None, None, Some(protect_env), None)
    {
        app.show_toast(format!("Failed saving .env guard: {err}"), Tone::Danger);
    }
    ui.label(TextRole::BodySmall.text("Protect .env").color(palette.text));
    ui.add_space(space::MD);

    let mut require_approval = repo.require_approval;
    if toggle_switch(ui, palette, &mut require_approval).changed()
        && let Err(err) =
            app.controller
                .update_repo(&repo.name, None, None, None, Some(require_approval))
    {
        app.show_toast(
            format!("Failed saving approval policy: {err}"),
            Tone::Danger,
        );
    }
    ui.label(
        TextRole::BodySmall
            .text("Approve Writes")
            .color(palette.text),
    );
}

fn remove_repo_with_toast(app: &mut LocalForgeApp, name: &str) {
    match app.controller.remove_repo(name) {
        Ok(()) => app.show_toast(format!("Removed '{name}'"), Tone::Warning),
        Err(e) => app.show_toast(e.to_string(), Tone::Danger),
    }
}

/// Renders the **Activity** tab with segmented outcome filters, live search,
/// and a responsive **Master-Detail Event Inspector**.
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
        "Real-time audit log of every tool call, resource read, and OAuth event. Select any row to inspect details.",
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
                    event_inspector_card(app, ui, ctx, palette, ev);
                }
            });
        });
    } else {
        if let Some(ev) = selected_event {
            event_inspector_card(app, ui, ctx, palette, ev);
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

fn event_inspector_card(
    app: &mut LocalForgeApp,
    ui: &mut Ui,
    ctx: &egui::Context,
    palette: Palette,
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

/// Renders the **Settings & Doctor** tab with Linear/Apple-style grouped setting rows.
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
    let heading = ev
        .repo
        .as_deref()
        .map_or_else(|| ev.action.clone(), |r| format!("{}  [{}]", ev.action, r));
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
