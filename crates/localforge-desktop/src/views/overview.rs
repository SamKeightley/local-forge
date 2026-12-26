//! **Overview** screen: adaptive setup rail, true-curved brand-gradient hero card,
//! responsive 4-column Bento KPI strip, Quick Connect card, and Recent Activity pulse.

use egui::{
    Align, Color32, CornerRadius, CursorIcon, Frame, Layout, Margin, Response, Sense, Stroke, Ui,
    Vec2, pos2, vec2,
};
use localforge_server::{BridgePhase, BridgeSnapshot};
use localforge_ui::{
    ACCENT_CTA, Icon, ON_ACCENT_CTA, ON_GRADIENT, Palette, TextRole, Tone, card, copy_well,
    copy_well_with_actions, danger_button, hero_card, hero_ghost_button, primary_button, radius,
    secondary_button, section_header, segmented_control, space, stat_tile,
};

use super::{alert_banner, audit_row};
use crate::app::{ConnectTab, LocalForgeApp, NavTab};

/// Renders the **Overview** screen.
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

    // 3. Responsive Bento KPI Strip (4 columns wide, 2x2 on compact windows)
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

    // 4. Progressive-disclosure Quick Connect card
    ui.add_space(space::CARD_GAP);
    quick_connect_card(app, ui, ctx, palette, snap);

    // 5. Recent Activity Pulse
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
