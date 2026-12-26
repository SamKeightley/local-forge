//! Obsidian Slate `ratatui` rendering views for `LocalForge TUI`.

use localforge_core::{AuditOutcome, PermissionTier};
use localforge_server::{BridgePhase, BridgeSnapshot};
use ratatui::Frame;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Cell, Paragraph, Row, Table, TableState, Tabs, Wrap};

use crate::{TuiState, TuiTab};

// Obsidian Slate color tokens matching `localforge-ui`
const BG: Color = Color::Rgb(0x0d, 0x10, 0x15);
const SURFACE: Color = Color::Rgb(0x14, 0x18, 0x1f);
const SURFACE_RAISED: Color = Color::Rgb(0x1c, 0x22, 0x2c);
const BORDER: Color = Color::Rgb(0x24, 0x2a, 0x35);
const PRIMARY: Color = Color::Rgb(0x4c, 0xae, 0xe3);
const TEXT: Color = Color::Rgb(0xee, 0xf1, 0xf6);
const MUTED: Color = Color::Rgb(0x9a, 0xa4, 0xb4);
const SUCCESS: Color = Color::Rgb(0x34, 0xd3, 0x99);
const WARNING: Color = Color::Rgb(0xfb, 0xbf, 0x24);
const DANGER: Color = Color::Rgb(0xf8, 0x71, 0x71);

/// Renders one complete TUI frame.
pub fn draw(frame: &mut Frame<'_>, state: &TuiState, snap: &BridgeSnapshot) {
    let area = frame.area();
    frame.render_widget(
        Block::default().style(Style::default().bg(BG).fg(TEXT)),
        area,
    );

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(3),
            Constraint::Min(8),
            Constraint::Length(2),
        ])
        .split(area);

    draw_header(frame, chunks[0], state, snap);

    match state.tab {
        TuiTab::Overview => draw_overview(frame, chunks[1], state, snap),
        TuiTab::Approvals => draw_approvals(frame, chunks[1], state, snap),
        TuiTab::Repos => draw_repos(frame, chunks[1], state, snap),
        TuiTab::Activity => draw_activity(frame, chunks[1], state, snap),
        TuiTab::Clients => draw_clients(frame, chunks[1], state, snap),
    }

    draw_footer(frame, chunks[2], state);
}

fn panel(title: &str) -> Block<'_> {
    Block::default()
        .title(Span::styled(
            format!(" {title} "),
            Style::default().fg(PRIMARY).add_modifier(Modifier::BOLD),
        ))
        .borders(Borders::ALL)
        .border_style(Style::default().fg(BORDER))
        .style(Style::default().bg(SURFACE).fg(TEXT))
}

fn draw_header(frame: &mut Frame<'_>, area: Rect, state: &TuiState, snap: &BridgeSnapshot) {
    let split = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Min(40), Constraint::Length(28)])
        .split(area);

    let pending = snap.pending_approvals.len();
    let approvals_label = if pending > 0 {
        format!("[2] Approvals ({pending}!)")
    } else {
        "[2] Approvals".to_owned()
    };

    let titles = [
        Line::from("[1] Overview"),
        Line::from(Span::styled(
            approvals_label,
            if pending > 0 {
                Style::default().fg(WARNING).add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(TEXT)
            },
        )),
        Line::from(format!("[3] Repos ({})", snap.repos.len())),
        Line::from("[4] Activity"),
        Line::from(format!(
            "[5] Clients ({})",
            snap.oauth_clients.len() + snap.sessions.len()
        )),
    ];

    let tabs = Tabs::new(titles)
        .block(panel("LocalForge TUI"))
        .select(state.tab.index())
        .style(Style::default().fg(MUTED))
        .highlight_style(
            Style::default()
                .fg(PRIMARY)
                .bg(SURFACE_RAISED)
                .add_modifier(Modifier::BOLD),
        );
    frame.render_widget(tabs, split[0]);

    let (badge, color) = match &snap.phase {
        BridgePhase::Running => ("● BRIDGE ONLINE", SUCCESS),
        BridgePhase::Starting => ("◐ STARTING…", WARNING),
        BridgePhase::Stopped => ("○ STOPPED", MUTED),
        BridgePhase::Error(_) => ("✖ ERROR", DANGER),
    };
    let status = Paragraph::new(Line::from(Span::styled(
        badge,
        Style::default().fg(color).add_modifier(Modifier::BOLD),
    )))
    .block(panel("Status"));
    frame.render_widget(status, split[1]);
}

fn draw_overview(frame: &mut Frame<'_>, area: Rect, state: &TuiState, snap: &BridgeSnapshot) {
    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(9),
            Constraint::Length(4),
            Constraint::Min(6),
        ])
        .split(area);

    // Connection card
    let token_display = if state.reveal_token {
        snap.bearer_token.as_str()
    } else {
        "••••••••••••••••••••••••••••  (press [t] to reveal)"
    };
    let dash_line = snap.dashboard_url.as_deref().unwrap_or("(disabled)");

    let tunnel_label = snap.tunnel_kind.to_string();
    let mut conn_lines = vec![
        kv_line("MCP Endpoint  ", &snap.mcp_url, PRIMARY),
        kv_line("Tunnel Mode   ", &tunnel_label, TEXT),
        kv_line("Pairing Code  ", &snap.pairing_code, WARNING),
        kv_line("Bearer Token  ", token_display, TEXT),
        kv_line("Web Dashboard ", dash_line, MUTED),
    ];
    if let BridgePhase::Error(err) = &snap.phase {
        conn_lines.push(kv_line("Error         ", err, DANGER));
    } else if let Some(warn) = &snap.warning {
        conn_lines.push(kv_line("Tunnel Notice ", warn, WARNING));
    }
    let conn = Paragraph::new(conn_lines)
        .block(panel("Cloud Agent Connection"))
        .wrap(Wrap { trim: true });
    frame.render_widget(conn, rows[0]);

    // KPI bar
    let kpis = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Percentage(25),
            Constraint::Percentage(25),
            Constraint::Percentage(25),
            Constraint::Percentage(25),
        ])
        .split(rows[1]);
    let enabled = snap.repos.iter().filter(|r| r.enabled).count();
    render_kpi(
        frame,
        kpis[0],
        "MCP Tools",
        &snap.tool_count.to_string(),
        PRIMARY,
    );
    render_kpi(
        frame,
        kpis[1],
        "Enabled Repos",
        &format!("{enabled}/{}", snap.repos.len()),
        SUCCESS,
    );
    render_kpi(
        frame,
        kpis[2],
        "Sessions / OAuth",
        &format!("{} / {}", snap.sessions.len(), snap.oauth_clients.len()),
        PRIMARY,
    );
    render_kpi(
        frame,
        kpis[3],
        "Pending Approvals",
        &snap.pending_approvals.len().to_string(),
        if snap.pending_approvals.is_empty() {
            MUTED
        } else {
            WARNING
        },
    );

    // Recent audit tail
    let audit_lines: Vec<Line<'_>> = if snap.recent_audit.is_empty() {
        vec![Line::from(Span::styled(
            "Waiting for cloud agent activity…",
            Style::default().fg(MUTED),
        ))]
    } else {
        snap.recent_audit
            .iter()
            .take(10)
            .map(format_audit_line)
            .collect()
    };
    let tail = Paragraph::new(audit_lines)
        .block(panel("Recent Agent Activity"))
        .wrap(Wrap { trim: true });
    frame.render_widget(tail, rows[2]);
}

fn draw_approvals(frame: &mut Frame<'_>, area: Rect, state: &TuiState, snap: &BridgeSnapshot) {
    if snap.pending_approvals.is_empty() {
        let msg = if snap.active_grants.is_empty() {
            "No pending agent actions. Toggle 'Approve Writes' ([g] on the Repos tab) to review mutations live.".to_owned()
        } else {
            format!(
                "No pending agent actions ({} active 15-minute auto-approval grant(s) in effect).",
                snap.active_grants.len()
            )
        };
        let empty = Paragraph::new(Line::from(Span::styled(msg, Style::default().fg(MUTED))))
            .block(panel("Pending Agent Approvals"))
            .wrap(Wrap { trim: true });
        frame.render_widget(empty, area);
        return;
    }

    let split = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Percentage(46), Constraint::Percentage(54)])
        .split(area);

    let rows: Vec<Row<'_>> = snap
        .pending_approvals
        .iter()
        .enumerate()
        .map(|(idx, item)| {
            let style = if idx == state.selected {
                Style::default()
                    .bg(SURFACE_RAISED)
                    .fg(WARNING)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(TEXT)
            };
            Row::new(vec![
                Cell::from(item.created_at.format("%H:%M:%S").to_string()),
                Cell::from(item.actor.clone()),
                Cell::from(item.repo.clone()),
                Cell::from(item.tool.clone()),
                Cell::from(item.summary.clone()),
            ])
            .style(style)
        })
        .collect();

    let table = Table::new(
        rows,
        [
            Constraint::Length(10),
            Constraint::Length(18),
            Constraint::Length(16),
            Constraint::Length(16),
            Constraint::Min(24),
        ],
    )
    .header(
        Row::new(["Time", "Actor", "Repo", "Tool", "Arguments"])
            .style(Style::default().fg(MUTED).add_modifier(Modifier::BOLD)),
    )
    .block(panel(
        "Pending Agent Approvals  ([a] Approve · [m] Allow 15m · [d] Deny)",
    ));
    let mut table_state = TableState::default().with_selected(Some(state.selected));
    frame.render_stateful_widget(table, split[0], &mut table_state);

    let preview_lines: Vec<Line<'_>> =
        snap.pending_approvals
            .get(state.selected)
            .map_or_else(Vec::new, |item| {
                let raw = item
                    .preview_diff
                    .as_deref()
                    .unwrap_or(item.summary.as_str());
                raw.lines()
                    .take(40)
                    .map(|line| {
                        let color = if line.starts_with("+++") || line.starts_with("---") {
                            MUTED
                        } else if line.starts_with('+') {
                            SUCCESS
                        } else if line.starts_with('-') {
                            DANGER
                        } else if line.starts_with("@@") || line.starts_with("$ ") {
                            PRIMARY
                        } else {
                            TEXT
                        };
                        Line::from(Span::styled(line.to_owned(), Style::default().fg(color)))
                    })
                    .collect()
            });
    let preview = Paragraph::new(preview_lines)
        .block(panel("Pre-Execution Diff / Command Preview"))
        .wrap(Wrap { trim: false });
    frame.render_widget(preview, split[1]);
}

fn draw_repos(frame: &mut Frame<'_>, area: Rect, state: &TuiState, snap: &BridgeSnapshot) {
    if snap.repos.is_empty() {
        let empty = Paragraph::new(Line::from(Span::styled(
            "No repositories registered. Run `localforge add <path>` or use LocalForge Desktop.",
            Style::default().fg(MUTED),
        )))
        .block(panel("Registered Repositories"));
        frame.render_widget(empty, area);
        return;
    }

    let rows: Vec<Row<'_>> = snap
        .repos
        .iter()
        .enumerate()
        .map(|(idx, repo)| {
            let tier_color = match repo.tier {
                PermissionTier::ReadOnly => MUTED,
                PermissionTier::Dev => PRIMARY,
                PermissionTier::Full => WARNING,
            };
            let base = if idx == state.selected {
                Style::default()
                    .bg(SURFACE_RAISED)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default()
            };
            Row::new(vec![
                Cell::from(repo.name.clone()).style(Style::default().fg(TEXT)),
                Cell::from(repo.tier.to_string()).style(Style::default().fg(tier_color)),
                Cell::from(if repo.enabled { "YES" } else { "NO" })
                    .style(Style::default().fg(if repo.enabled { SUCCESS } else { DANGER })),
                Cell::from(if repo.protect_env_files { "ON" } else { "OFF" }).style(
                    Style::default().fg(if repo.protect_env_files {
                        SUCCESS
                    } else {
                        WARNING
                    }),
                ),
                Cell::from(if repo.require_approval {
                    "PROMPT"
                } else {
                    "AUTO"
                })
                .style(Style::default().fg(if repo.require_approval {
                    WARNING
                } else {
                    MUTED
                })),
                Cell::from(repo.path.display().to_string()).style(Style::default().fg(MUTED)),
            ])
            .style(base)
        })
        .collect();

    let table = Table::new(
        rows,
        [
            Constraint::Length(18),
            Constraint::Length(11),
            Constraint::Length(9),
            Constraint::Length(10),
            Constraint::Length(12),
            Constraint::Min(24),
        ],
    )
    .header(
        Row::new(["Alias", "Tier", "Enabled", ".env Guard", "Writes", "Path"])
            .style(Style::default().fg(MUTED).add_modifier(Modifier::BOLD)),
    )
    .block(panel(
        "Repositories  ([Space] Enable · [p] Tier · [g] Approve Writes · [e] .env Guard)",
    ));
    let mut table_state = TableState::default().with_selected(Some(state.selected));
    frame.render_stateful_widget(table, area, &mut table_state);
}

fn draw_activity(frame: &mut Frame<'_>, area: Rect, state: &TuiState, snap: &BridgeSnapshot) {
    let filtered: Vec<_> = snap
        .recent_audit
        .iter()
        .filter(|e| state.filter.matches(e.outcome))
        .collect();

    let title = format!(
        "Live Activity  (Filter: {} — [f] cycle · [u] Undo/Revert file)",
        state.filter.label()
    );

    if filtered.is_empty() {
        let empty = Paragraph::new(Line::from(Span::styled(
            "No matching audit events yet.",
            Style::default().fg(MUTED),
        )))
        .block(panel(&title));
        frame.render_widget(empty, area);
        return;
    }

    let rows: Vec<Row<'_>> = filtered
        .iter()
        .enumerate()
        .map(|(idx, ev)| {
            let (label, color) = match ev.outcome {
                AuditOutcome::Success => ("OK", SUCCESS),
                AuditOutcome::Denied => ("DENIED", WARNING),
                AuditOutcome::Error => ("ERR", DANGER),
            };
            let base = if idx == state.selected {
                Style::default()
                    .bg(SURFACE_RAISED)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default()
            };
            let can_revert = ev.revert_id.is_some_and(|id| {
                snap.reverts
                    .iter()
                    .find(|r| r.id == id)
                    .is_none_or(|r| !r.reverted)
            });
            let action_label = if can_revert {
                format!("{} [undo]", ev.action)
            } else {
                ev.action.clone()
            };
            Row::new(vec![
                Cell::from(ev.timestamp.format("%H:%M:%S").to_string())
                    .style(Style::default().fg(MUTED)),
                Cell::from(label).style(Style::default().fg(color)),
                Cell::from(action_label).style(Style::default().fg(TEXT)),
                Cell::from(ev.repo.clone().unwrap_or_else(|| "—".to_owned()))
                    .style(Style::default().fg(PRIMARY)),
                Cell::from(format!("{}ms", ev.duration_ms)).style(Style::default().fg(MUTED)),
                Cell::from(ev.summary.clone()).style(Style::default().fg(MUTED)),
            ])
            .style(base)
        })
        .collect();

    let table = Table::new(
        rows,
        [
            Constraint::Length(10),
            Constraint::Length(8),
            Constraint::Length(20),
            Constraint::Length(14),
            Constraint::Length(8),
            Constraint::Min(20),
        ],
    )
    .header(
        Row::new(["Time", "Status", "Action", "Repo", "Dur", "Summary"])
            .style(Style::default().fg(MUTED).add_modifier(Modifier::BOLD)),
    )
    .block(panel(&title));
    let mut table_state = TableState::default().with_selected(Some(state.selected));
    frame.render_stateful_widget(table, area, &mut table_state);
}

fn draw_clients(frame: &mut Frame<'_>, area: Rect, state: &TuiState, snap: &BridgeSnapshot) {
    let mut rows = Vec::new();
    let mut idx = 0_usize;

    for client in &snap.oauth_clients {
        let base = if idx == state.selected {
            Style::default()
                .bg(SURFACE_RAISED)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default()
        };
        rows.push(
            Row::new(vec![
                Cell::from("OAuth 2.1").style(Style::default().fg(SUCCESS)),
                Cell::from(client.client_name.clone()).style(Style::default().fg(TEXT)),
                Cell::from(client.client_id.clone()).style(Style::default().fg(MUTED)),
                Cell::from(format!("{} active token(s)", client.active_tokens))
                    .style(Style::default().fg(PRIMARY)),
            ])
            .style(base),
        );
        idx += 1;
    }

    for session in &snap.sessions {
        let base = if idx == state.selected {
            Style::default()
                .bg(SURFACE_RAISED)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default()
        };
        rows.push(
            Row::new(vec![
                Cell::from("Session").style(Style::default().fg(PRIMARY)),
                Cell::from(session.client_name.clone()).style(Style::default().fg(TEXT)),
                Cell::from(session.actor.clone()).style(Style::default().fg(MUTED)),
                Cell::from(format!(
                    "MCP {} · {}",
                    session.protocol_version,
                    &session.id[..session.id.len().min(8)]
                ))
                .style(Style::default().fg(MUTED)),
            ])
            .style(base),
        );
        idx += 1;
    }

    if rows.is_empty() {
        let empty = Paragraph::new(Line::from(Span::styled(
            "No connected OAuth clients or active MCP sessions yet.",
            Style::default().fg(MUTED),
        )))
        .block(panel("Connected Clients & Sessions  ([x] Revoke / End)"));
        frame.render_widget(empty, area);
        return;
    }

    let table = Table::new(
        rows,
        [
            Constraint::Length(12),
            Constraint::Length(22),
            Constraint::Length(26),
            Constraint::Min(20),
        ],
    )
    .header(
        Row::new(["Type", "Client", "Identifier / Actor", "Details"])
            .style(Style::default().fg(MUTED).add_modifier(Modifier::BOLD)),
    )
    .block(panel("Connected Clients & Sessions  ([x] Revoke / End)"));
    let mut table_state = TableState::default().with_selected(Some(state.selected));
    frame.render_stateful_widget(table, area, &mut table_state);
}

fn draw_footer(frame: &mut Frame<'_>, area: Rect, state: &TuiState) {
    let text = state.active_notice().map_or_else(
        || {
            Line::from(vec![
                Span::styled(" [1-5/Tab] ", Style::default().fg(PRIMARY)),
                Span::styled("Tabs  ", Style::default().fg(MUTED)),
                Span::styled("[s] ", Style::default().fg(PRIMARY)),
                Span::styled("Start/Stop  ", Style::default().fg(MUTED)),
                Span::styled("[t] ", Style::default().fg(PRIMARY)),
                Span::styled("Reveal Token  ", Style::default().fg(MUTED)),
                Span::styled("[r] ", Style::default().fg(PRIMARY)),
                Span::styled("Rotate Pairing  ", Style::default().fg(MUTED)),
                Span::styled("[q] ", Style::default().fg(DANGER)),
                Span::styled("Quit", Style::default().fg(MUTED)),
            ])
        },
        |notice| {
            Line::from(Span::styled(
                format!(" {notice}"),
                Style::default().fg(SUCCESS).add_modifier(Modifier::BOLD),
            ))
        },
    );

    let bar = Paragraph::new(text).style(Style::default().bg(SURFACE).fg(TEXT));
    frame.render_widget(bar, area);
}

fn render_kpi(frame: &mut Frame<'_>, area: Rect, title: &str, value: &str, color: Color) {
    let widget = Paragraph::new(Line::from(Span::styled(
        value,
        Style::default().fg(color).add_modifier(Modifier::BOLD),
    )))
    .block(panel(title));
    frame.render_widget(widget, area);
}

fn kv_line<'a>(label: &'a str, value: &'a str, color: Color) -> Line<'a> {
    Line::from(vec![
        Span::styled(label, Style::default().fg(MUTED)),
        Span::styled(value, Style::default().fg(color)),
    ])
}

fn format_audit_line(ev: &localforge_core::AuditEvent) -> Line<'_> {
    let (badge, color) = match ev.outcome {
        AuditOutcome::Success => ("OK ", SUCCESS),
        AuditOutcome::Denied => ("DEN", WARNING),
        AuditOutcome::Error => ("ERR", DANGER),
    };
    let repo = ev
        .repo
        .as_deref()
        .map(|r| format!(" [{r}]"))
        .unwrap_or_default();
    Line::from(vec![
        Span::styled(
            format!("{} ", ev.timestamp.format("%H:%M:%S")),
            Style::default().fg(MUTED),
        ),
        Span::styled(format!("[{badge}] "), Style::default().fg(color)),
        Span::styled(
            format!("{}{repo} ", ev.action),
            Style::default().fg(TEXT).add_modifier(Modifier::BOLD),
        ),
        Span::styled(ev.summary.clone(), Style::default().fg(MUTED)),
    ])
}
