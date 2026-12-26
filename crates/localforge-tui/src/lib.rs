//! 60-FPS Rust Terminal UI (`ratatui` + `crossterm`) for `LocalForge`.
//!
//! Styled in the **Smoked Gunmetal** palette to match `LocalForge Desktop`,
//! embedding [`localforge_server::BridgeController`] directly for 1-key
//! start/stop, live pending approvals, repository permission management,
//! real-time audit streaming, and OAuth/session revocation.

#![forbid(unsafe_code)]

mod render;

use std::io::{self, Stdout};
use std::path::PathBuf;
use std::time::{Duration, Instant};

use crossterm::event::{self, Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use crossterm::execute;
use crossterm::terminal::{
    EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode,
};
use localforge_core::{ApprovalDecision, AuditOutcome, PermissionTier};
use localforge_server::{BridgeController, BridgePhase, BridgeSnapshot};
use ratatui::Terminal;
use ratatui::backend::CrosstermBackend;

/// Active screen tab inside the TUI.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TuiTab {
    /// Connection banner, credentials, KPIs, and recent activity.
    Overview,
    /// Interactive approval queue (`a` approve / `d` deny).
    Approvals,
    /// Repository toggles and permission tier cycler.
    Repos,
    /// Scrollable live audit feed with filter.
    Activity,
    /// Connected MCP sessions and OAuth 2.1 clients.
    Clients,
}

impl TuiTab {
    /// All tabs in display order.
    pub const ALL: [Self; 5] = [
        Self::Overview,
        Self::Approvals,
        Self::Repos,
        Self::Activity,
        Self::Clients,
    ];

    /// Numeric index (`0..5`).
    pub const fn index(self) -> usize {
        match self {
            Self::Overview => 0,
            Self::Approvals => 1,
            Self::Repos => 2,
            Self::Activity => 3,
            Self::Clients => 4,
        }
    }

    /// Moves to the next tab cyclically.
    #[must_use]
    pub const fn next(self) -> Self {
        match self {
            Self::Overview => Self::Approvals,
            Self::Approvals => Self::Repos,
            Self::Repos => Self::Activity,
            Self::Activity => Self::Clients,
            Self::Clients => Self::Overview,
        }
    }

    /// Moves to the previous tab cyclically.
    #[must_use]
    pub const fn prev(self) -> Self {
        match self {
            Self::Overview => Self::Clients,
            Self::Approvals => Self::Overview,
            Self::Repos => Self::Approvals,
            Self::Activity => Self::Repos,
            Self::Clients => Self::Activity,
        }
    }
}

/// Filter applied in the Activity tab.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActivityFilter {
    /// Show all events.
    All,
    /// Show only successful actions.
    Success,
    /// Show only denied actions.
    Denied,
    /// Show only failed actions.
    Error,
}

impl ActivityFilter {
    /// Cycles to the next filter.
    #[must_use]
    pub const fn next(self) -> Self {
        match self {
            Self::All => Self::Success,
            Self::Success => Self::Denied,
            Self::Denied => Self::Error,
            Self::Error => Self::All,
        }
    }

    /// Display label.
    pub const fn label(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::Success => "Success",
            Self::Denied => "Denied",
            Self::Error => "Error",
        }
    }

    /// Returns `true` if `outcome` matches this filter.
    pub const fn matches(self, outcome: AuditOutcome) -> bool {
        match self {
            Self::All => true,
            Self::Success => matches!(outcome, AuditOutcome::Success),
            Self::Denied => matches!(outcome, AuditOutcome::Denied),
            Self::Error => matches!(outcome, AuditOutcome::Error),
        }
    }
}

/// Mutable interactive state for the TUI event loop.
pub struct TuiState {
    /// Current active tab.
    pub tab: TuiTab,
    /// Whether the persistent Bearer token is revealed.
    pub reveal_token: bool,
    /// Selected row index on the active tab.
    pub selected: usize,
    /// Activity outcome filter.
    pub filter: ActivityFilter,
    /// Transient footer status message.
    pub status_notice: Option<(String, Instant)>,
    /// Set to `true` when the user requests exit.
    pub should_quit: bool,
}

impl Default for TuiState {
    fn default() -> Self {
        Self {
            tab: TuiTab::Overview,
            reveal_token: false,
            selected: 0,
            filter: ActivityFilter::All,
            status_notice: None,
            should_quit: false,
        }
    }
}

impl TuiState {
    /// Sets a brief status message shown in the footer bar for 3 seconds.
    pub fn notify(&mut self, msg: impl Into<String>) {
        self.status_notice = Some((msg.into(), Instant::now() + Duration::from_secs(3)));
    }

    /// Returns the currently active status message, if unexpired.
    pub fn active_notice(&self) -> Option<&str> {
        self.status_notice
            .as_ref()
            .filter(|(_, exp)| Instant::now() < *exp)
            .map(|(msg, _)| msg.as_str())
    }
}

/// RAII guard restoring terminal mode and leaving the alternate screen on drop.
struct TerminalGuard {
    terminal: Terminal<CrosstermBackend<Stdout>>,
}

impl TerminalGuard {
    fn enter() -> io::Result<Self> {
        enable_raw_mode()?;
        let mut stdout = io::stdout();
        execute!(stdout, EnterAlternateScreen)?;
        let backend = CrosstermBackend::new(stdout);
        let terminal = Terminal::new(backend)?;
        Ok(Self { terminal })
    }
}

impl Drop for TerminalGuard {
    fn drop(&mut self) {
        let _ = disable_raw_mode();
        let _ = execute!(self.terminal.backend_mut(), LeaveAlternateScreen);
        let _ = self.terminal.show_cursor();
    }
}

/// Launches the 60-FPS `LocalForge` TUI with an embedded background MCP bridge.
///
/// # Errors
///
/// Returns an error string if configuration loading or terminal setup fails.
pub async fn run_tui(config_path: PathBuf) -> Result<(), String> {
    let controller = BridgeController::load(config_path).map_err(|e| e.to_string())?;

    // Start the bridge asynchronously so the TUI opens instantaneously.
    let starter = controller.clone();
    tokio::spawn(async move {
        starter.start().await;
    });

    let mut guard = TerminalGuard::enter().map_err(|e| format!("terminal setup failed: {e}"))?;
    let mut state = TuiState::default();
    let frame_tick = Duration::from_millis(16); // ~60 FPS cadence

    while !state.should_quit {
        let snap = controller.snapshot();
        clamp_selection(&mut state, &snap);

        guard
            .terminal
            .draw(|frame| render::draw(frame, &state, &snap))
            .map_err(|e| format!("terminal draw failed: {e}"))?;

        if event::poll(frame_tick).map_err(|e| format!("event poll failed: {e}"))?
            && let Event::Key(key) = event::read().map_err(|e| format!("event read failed: {e}"))?
            && key.kind == KeyEventKind::Press
        {
            handle_key(&mut state, &controller, &snap, key);
        }
    }

    controller.stop().await;
    Ok(())
}

fn clamp_selection(state: &mut TuiState, snap: &BridgeSnapshot) {
    let len = match state.tab {
        TuiTab::Overview => 0,
        TuiTab::Approvals => snap.pending_approvals.len(),
        TuiTab::Repos => snap.repos.len(),
        TuiTab::Activity => snap
            .recent_audit
            .iter()
            .filter(|e| state.filter.matches(e.outcome))
            .count(),
        TuiTab::Clients => snap.oauth_clients.len() + snap.sessions.len(),
    };
    if len == 0 {
        state.selected = 0;
    } else if state.selected >= len {
        state.selected = len - 1;
    }
}

fn handle_key(
    state: &mut TuiState,
    controller: &BridgeController,
    snap: &BridgeSnapshot,
    key: KeyEvent,
) {
    if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('c') {
        state.should_quit = true;
        return;
    }

    match key.code {
        KeyCode::Char('q') => state.should_quit = true,
        KeyCode::Char('1') => {
            state.tab = TuiTab::Overview;
            state.selected = 0;
        }
        KeyCode::Char('2') => {
            state.tab = TuiTab::Approvals;
            state.selected = 0;
        }
        KeyCode::Char('3') => {
            state.tab = TuiTab::Repos;
            state.selected = 0;
        }
        KeyCode::Char('4') => {
            state.tab = TuiTab::Activity;
            state.selected = 0;
        }
        KeyCode::Char('5') => {
            state.tab = TuiTab::Clients;
            state.selected = 0;
        }
        KeyCode::Tab => {
            state.tab = state.tab.next();
            state.selected = 0;
        }
        KeyCode::BackTab => {
            state.tab = state.tab.prev();
            state.selected = 0;
        }
        KeyCode::Up | KeyCode::Char('k') => {
            state.selected = state.selected.saturating_sub(1);
        }
        KeyCode::Down | KeyCode::Char('j') => {
            state.selected = state.selected.saturating_add(1);
        }
        KeyCode::Char('t') => {
            state.reveal_token = !state.reveal_token;
            state.notify(if state.reveal_token {
                "Bearer token revealed"
            } else {
                "Bearer token hidden"
            });
        }
        KeyCode::Char('r') => {
            let next = controller.rotate_pairing_code();
            state.notify(format!("Rotated pairing code -> {next}"));
        }
        KeyCode::Char('s') => {
            let ctrl = controller.clone();
            match snap.phase {
                BridgePhase::Running => {
                    tokio::spawn(async move { ctrl.stop().await });
                    state.notify("Stopping LocalForge bridge…");
                }
                BridgePhase::Stopped | BridgePhase::Error(_) => {
                    tokio::spawn(async move { ctrl.start().await });
                    state.notify("Starting LocalForge bridge…");
                }
                BridgePhase::Starting => {}
            }
        }
        other => handle_tab_action(state, controller, snap, other),
    }
}

#[allow(clippy::too_many_lines)]
fn handle_tab_action(
    state: &mut TuiState,
    controller: &BridgeController,
    snap: &BridgeSnapshot,
    code: KeyCode,
) {
    match state.tab {
        TuiTab::Approvals => {
            if let Some(item) = snap.pending_approvals.get(state.selected) {
                match code {
                    KeyCode::Char('a') | KeyCode::Enter => {
                        if controller.resolve_approval(item.id, ApprovalDecision::Approve) {
                            state.notify(format!("Approved {} [{}]", item.tool, item.repo));
                        } else {
                            state.notify("Approval already resolved or expired");
                        }
                    }
                    KeyCode::Char('m' | 'A') => {
                        if controller.resolve_approval(item.id, ApprovalDecision::ApproveSession) {
                            state.notify(format!(
                                "Allowed {} [{}] for 15 minutes",
                                item.tool, item.repo
                            ));
                        } else {
                            state.notify("Approval already resolved or expired");
                        }
                    }
                    KeyCode::Char('d') => {
                        if controller.resolve_approval(item.id, ApprovalDecision::Deny) {
                            state.notify(format!("Denied {} [{}]", item.tool, item.repo));
                        } else {
                            state.notify("Approval already resolved or expired");
                        }
                    }
                    _ => {}
                }
            }
        }
        TuiTab::Repos => {
            if let Some(repo) = snap.repos.get(state.selected) {
                match code {
                    KeyCode::Char(' ') => {
                        let next = !repo.enabled;
                        match controller.update_repo(&repo.name, Some(next), None, None, None) {
                            Ok(_) => state.notify(format!(
                                "{} -> {}",
                                repo.name,
                                if next { "enabled" } else { "disabled" }
                            )),
                            Err(err) => state.notify(format!("Failed updating repo: {err}")),
                        }
                    }
                    KeyCode::Char('p') => {
                        let next = match repo.tier {
                            PermissionTier::ReadOnly => PermissionTier::Dev,
                            PermissionTier::Dev => PermissionTier::Full,
                            PermissionTier::Full => PermissionTier::ReadOnly,
                        };
                        match controller.update_repo(&repo.name, None, Some(next), None, None) {
                            Ok(_) => state.notify(format!("{} tier -> {next}", repo.name)),
                            Err(err) => state.notify(format!("Failed updating tier: {err}")),
                        }
                    }
                    KeyCode::Char('g') => {
                        let next = !repo.require_approval;
                        match controller.update_repo(&repo.name, None, None, None, Some(next)) {
                            Ok(_) => state.notify(format!(
                                "{} Approve Writes -> {}",
                                repo.name,
                                if next { "ON" } else { "OFF" }
                            )),
                            Err(err) => state.notify(format!("Failed updating policy: {err}")),
                        }
                    }
                    KeyCode::Char('e') => {
                        let next = !repo.protect_env_files;
                        match controller.update_repo(&repo.name, None, None, Some(next), None) {
                            Ok(_) => state.notify(format!(
                                "{} .env guard -> {}",
                                repo.name,
                                if next { "ON" } else { "OFF" }
                            )),
                            Err(err) => state.notify(format!("Failed updating .env guard: {err}")),
                        }
                    }
                    _ => {}
                }
            }
        }
        TuiTab::Activity => match code {
            KeyCode::Char('f') => {
                state.filter = state.filter.next();
                state.selected = 0;
                state.notify(format!("Activity filter: {}", state.filter.label()));
            }
            KeyCode::Char('u') => {
                let filtered: Vec<_> = snap
                    .recent_audit
                    .iter()
                    .filter(|e| state.filter.matches(e.outcome))
                    .collect();
                if let Some(ev) = filtered.get(state.selected) {
                    if let Some(revert_id) = ev.revert_id {
                        match controller.revert_mutation(revert_id) {
                            Ok(sum) => state.notify(format!(
                                "Reverted {} on {} [{}]",
                                sum.tool, sum.relative_path, sum.repo
                            )),
                            Err(err) => state.notify(format!("Revert failed: {err}")),
                        }
                    } else {
                        state.notify("Selected event has no file revert checkpoint");
                    }
                }
            }
            _ => {}
        },
        TuiTab::Clients => {
            if code == KeyCode::Char('x') {
                if state.selected < snap.oauth_clients.len() {
                    let client = &snap.oauth_clients[state.selected];
                    if controller.revoke_oauth_client(&client.client_id) {
                        state.notify(format!("Revoked OAuth client '{}'", client.client_name));
                    } else {
                        state.notify("OAuth client was already revoked");
                    }
                } else {
                    let s_idx = state.selected - snap.oauth_clients.len();
                    if let Some(session) = snap.sessions.get(s_idx) {
                        if controller.terminate_session(&session.id) {
                            state.notify(format!("Ended session '{}'", session.client_name));
                        } else {
                            state.notify("Session already ended");
                        }
                    }
                }
            }
        }
        TuiTab::Overview => {}
    }
}
