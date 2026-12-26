//! Shared in-process lifecycle controller for running the `LocalForge` MCP server,
//! optional local Web Dashboard, and pluggable HTTPS tunnel inside desktop and TUI apps.

use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use chrono::Utc;
use localforge_auth::{AuthStore, OAuthClientSummary, OAuthTokenSummary, generate_bearer_token};
use localforge_core::{
    ApprovalBroker, ApprovalDecision, AuditEvent, AuditLog, AuditOutcome, Config, CoreResult,
    PendingApproval, PermissionTier, RepositoryConfig, RevertStore, RevertSummary,
    SessionApprovalGrant, TunnelConfig, TunnelKind, WorkspaceRegistry,
};
use localforge_mcp::{McpServer, SessionInfo};
use localforge_tools::{
    build_mcp_server_with_reverts, create_managed_worktree, remove_managed_worktree,
};
use localforge_tunnel::{ActiveTunnel, find_existing_cloudflared, start_tunnel};
use serde_json::json;
use tokio::net::TcpListener;
use tokio::task::JoinHandle;
use tracing::{error, warn};
use uuid::Uuid;

use crate::dashboard::build_dashboard_router;
use crate::mcp_http::build_mcp_router;
use crate::state::AppState;

/// Current runtime phase of the embedded `LocalForge` bridge.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BridgePhase {
    /// Listeners and tunnel are stopped.
    Stopped,
    /// Listeners are binding and/or the tunnel is negotiating a public URL.
    Starting,
    /// Bridge is live and serving requests.
    Running,
    /// Bridge encountered a fatal startup error.
    Error(String),
}

/// Diagnostic probe result for a local CLI dependency (`git`, `gh`, `cloudflared`, `tailscale`).
#[derive(Debug, Clone)]
pub struct ToolCheck {
    /// Executable name.
    pub name: String,
    /// Whether the tool was found and succeeded.
    pub installed: bool,
    /// Detected version line or missing hint.
    pub detail: String,
    /// Purpose of the tool in `LocalForge`.
    pub purpose: String,
}

/// End-to-end probe result verifying the live MCP URL (including HTTPS tunnels).
#[derive(Debug, Clone)]
pub struct ProbeResult {
    /// Whether `initialize` and `tools/list` succeeded over HTTP(S).
    pub ok: bool,
    /// Round-trip latency in milliseconds.
    pub latency_ms: u64,
    /// Number of tools reported by the remote endpoint.
    pub tool_count: usize,
    /// Human-readable summary or error message.
    pub detail: String,
}

/// Immutable point-in-time snapshot rendered by the egui Desktop app and Rust TUI.
#[derive(Debug, Clone)]
pub struct BridgeSnapshot {
    /// Current lifecycle phase.
    pub phase: BridgePhase,
    /// Optional non-fatal tunnel fallback warning.
    pub warning: Option<String>,
    /// Public MCP endpoint URL (`<public_url>/mcp`).
    pub mcp_url: String,
    /// Local Web Dashboard URL when enabled.
    pub dashboard_url: Option<String>,
    /// Active tunnel kind.
    pub tunnel_kind: TunnelKind,
    /// Current persistent Bearer token.
    pub bearer_token: String,
    /// Current OAuth browser-consent pairing code.
    pub pairing_code: String,
    /// Remaining seconds in an active one-shot auto-pairing window, if open.
    pub pairing_window_secs: Option<i64>,
    /// Built-in static OAuth Client ID for connector UIs that do not use DCR.
    pub manual_client_id: String,
    /// Built-in static OAuth Client Secret for connector UIs that do not use DCR.
    pub manual_client_secret: String,
    /// Number of registered MCP tools.
    pub tool_count: usize,
    /// Path to `config.toml`.
    pub config_path: PathBuf,
    /// Current server & tunnel configuration.
    pub config: Config,
    /// Registered repositories.
    pub repos: Vec<RepositoryConfig>,
    /// Pending interactive approval requests.
    pub pending_approvals: Vec<PendingApproval>,
    /// Active 15-minute scoped session auto-approval grants.
    pub active_grants: Vec<SessionApprovalGrant>,
    /// Recent pre-mutation file snapshots available for 1-click Revert.
    pub reverts: Vec<RevertSummary>,
    /// Active MCP client sessions.
    pub sessions: Vec<SessionInfo>,
    /// Registered OAuth 2.1 clients.
    pub oauth_clients: Vec<OAuthClientSummary>,
    /// Active OAuth 2.1 access tokens.
    pub oauth_tokens: Vec<OAuthTokenSummary>,
    /// Recent audit events ordered newest-first.
    pub recent_audit: Vec<AuditEvent>,
}

struct RunningHandles {
    mcp_task: JoinHandle<()>,
    dashboard_task: Option<JoinHandle<()>>,
    tunnel: Option<ActiveTunnel>,
    dashboard_url: Option<String>,
}

struct Inner {
    phase: BridgePhase,
    warning: Option<String>,
    handles: Option<RunningHandles>,
    generation: u64,
    cancel_start: Option<tokio::sync::oneshot::Sender<()>>,
}

/// Thread-safe bridge controller embedded directly in `localforge-desktop` and `localforge-tui`.
#[derive(Clone)]
pub struct BridgeController {
    config_path: PathBuf,
    registry: WorkspaceRegistry,
    auth: AuthStore,
    audit: AuditLog,
    approvals: ApprovalBroker,
    reverts: RevertStore,
    mcp: McpServer,
    state: AppState,
    inner: Arc<Mutex<Inner>>,
}

impl BridgeController {
    /// Loads `config_path` (creating a fresh Bearer token if missing) and constructs
    /// a stopped [`BridgeController`] ready to be started on demand.
    ///
    /// # Errors
    ///
    /// Returns a [`localforge_core::CoreError`] if reading or saving `config.toml` fails.
    pub fn load(config_path: PathBuf) -> CoreResult<Self> {
        let mut cfg = Config::load(&config_path)?;
        if cfg
            .bearer_token
            .as_deref()
            .is_none_or(|t| t.trim().is_empty())
        {
            cfg.bearer_token = Some(generate_bearer_token());
            cfg.save(&config_path)?;
        }

        let bearer_token = cfg
            .bearer_token
            .clone()
            .unwrap_or_else(generate_bearer_token);
        let initial_url = format!("http://127.0.0.1:{}", cfg.server.mcp_port);
        let tunnel_kind = cfg.tunnel.kind;

        let registry = WorkspaceRegistry::new(cfg, Some(config_path.clone()));
        let audit = AuditLog::default();
        let approvals = ApprovalBroker::default();
        let reverts = RevertStore::default();
        let auth_state_path = config_path.with_file_name("auth-state.json");
        let auth = AuthStore::with_state_path(bearer_token, auth_state_path);
        let mcp = build_mcp_server_with_reverts(
            registry.clone(),
            audit.clone(),
            Some(approvals.clone()),
            reverts.clone(),
        );
        let state = AppState::new(
            mcp.clone(),
            registry.clone(),
            auth.clone(),
            audit.clone(),
            approvals.clone(),
            &initial_url,
            tunnel_kind,
        )
        .with_reverts(reverts.clone());

        Ok(Self {
            config_path,
            registry,
            auth,
            audit,
            approvals,
            reverts,
            mcp,
            state,
            inner: Arc::new(Mutex::new(Inner {
                phase: BridgePhase::Stopped,
                warning: None,
                handles: None,
                generation: 0,
                cancel_start: None,
            })),
        })
    }

    /// Starts the MCP HTTP listener, optional local Web Dashboard, and configured HTTPS tunnel.
    ///
    /// If the bridge is already running or starting, this is a no-op. Cancel-safe
    /// against concurrent [`Self::stop`] calls via monotonic generation tracking.
    #[allow(clippy::too_many_lines)]
    pub async fn start(&self) {
        let (my_gen, cancel_rx) = {
            let Ok(mut guard) = self.inner.lock() else {
                return;
            };
            if matches!(guard.phase, BridgePhase::Running | BridgePhase::Starting) {
                return;
            }
            guard.generation = guard.generation.wrapping_add(1);
            let my_gen = guard.generation;
            let (tx, rx) = tokio::sync::oneshot::channel();
            guard.phase = BridgePhase::Starting;
            guard.warning = None;
            guard.cancel_start = Some(tx);
            (my_gen, rx)
        };

        let cfg = self.registry.config_snapshot();
        let mcp_port = cfg.server.mcp_port;
        let dashboard_port = cfg.server.dashboard_port;
        let dashboard_enabled = cfg.server.dashboard_enabled;

        let initial_url = format!("http://127.0.0.1:{mcp_port}");
        self.state.set_public_url(&initial_url);

        let mcp_addr: SocketAddr = match format!("{}:{mcp_port}", cfg.server.mcp_host).parse() {
            Ok(addr) => addr,
            Err(err) => {
                self.set_error_if_gen(my_gen, format!("invalid MCP bind address: {err}"));
                return;
            }
        };

        let mcp_listener = match TcpListener::bind(mcp_addr).await {
            Ok(l) => l,
            Err(err) => {
                self.set_error_if_gen(my_gen, format!("failed to bind MCP port {mcp_addr}: {err}"));
                return;
            }
        };

        if !self.is_current_generation(my_gen) {
            return;
        }

        let mcp_router = build_mcp_router(self.state.clone());
        let mcp_task = tokio::spawn(async move {
            if let Err(err) = axum::serve(mcp_listener, mcp_router).await {
                error!(error = %err, "MCP HTTP server exited");
            }
        });

        let (dashboard_task, dashboard_url) = if dashboard_enabled {
            let dash_addr: SocketAddr = match format!("127.0.0.1:{dashboard_port}").parse() {
                Ok(addr) => addr,
                Err(err) => {
                    mcp_task.abort();
                    self.set_error_if_gen(my_gen, format!("invalid dashboard bind address: {err}"));
                    return;
                }
            };
            match TcpListener::bind(dash_addr).await {
                Ok(listener) => {
                    let dash_router = build_dashboard_router(self.state.clone());
                    let handle = tokio::spawn(async move {
                        if let Err(err) = axum::serve(listener, dash_router).await {
                            error!(error = %err, "Dashboard server exited");
                        }
                    });
                    (
                        Some(handle),
                        Some(format!("http://127.0.0.1:{dashboard_port}")),
                    )
                }
                Err(err) => {
                    mcp_task.abort();
                    self.set_error_if_gen(
                        my_gen,
                        format!("failed to bind dashboard port {dash_addr}: {err}"),
                    );
                    return;
                }
            }
        } else {
            (None, None)
        };

        let tunnel_outcome = tokio::select! {
            _ = cancel_rx => None,
            res = start_tunnel(&cfg.tunnel, mcp_port) => Some(res),
        };

        let Some(tunnel_res) = tunnel_outcome else {
            mcp_task.abort();
            if let Some(dash) = dashboard_task {
                dash.abort();
            }
            return;
        };

        let (tunnel, warning) = match tunnel_res {
            Ok(active) => {
                self.state.set_public_url(active.public_url());
                (Some(active), None)
            }
            Err(err) => {
                warn!(error = %err, "Tunnel unavailable; continuing on localhost HTTP");
                (None, Some(err.to_string()))
            }
        };

        let new_handles = RunningHandles {
            mcp_task,
            dashboard_task,
            tunnel,
            dashboard_url,
        };

        let rejected = match self.inner.lock() {
            Ok(mut guard) => {
                if guard.generation == my_gen {
                    guard.cancel_start = None;
                    guard.phase = BridgePhase::Running;
                    guard.warning = warning;
                    guard.handles = Some(new_handles);
                    None
                } else {
                    Some(new_handles)
                }
            }
            Err(_) => Some(new_handles),
        };

        if let Some(handles) = rejected {
            if let Some(active) = handles.tunnel {
                active.shutdown().await;
            }
            handles.mcp_task.abort();
            if let Some(dash) = handles.dashboard_task {
                dash.abort();
            }
        }
    }

    /// Cleanly stops the HTTPS tunnel, cancels any in-flight startup, and shuts
    /// down all HTTP listeners.
    pub async fn stop(&self) {
        let (cancel, taken) = self.inner.lock().map_or((None, None), |mut guard| {
            guard.generation = guard.generation.wrapping_add(1);
            guard.phase = BridgePhase::Stopped;
            guard.warning = None;
            (guard.cancel_start.take(), guard.handles.take())
        });

        if let Some(tx) = cancel {
            let _ = tx.send(());
        }

        if let Some(handles) = taken {
            if let Some(tunnel) = handles.tunnel {
                tunnel.shutdown().await;
            }
            handles.mcp_task.abort();
            if let Some(dash) = handles.dashboard_task {
                dash.abort();
            }
        }
    }

    /// Captures a complete, immutable [`BridgeSnapshot`] for rendering a UI frame.
    pub fn snapshot(&self) -> BridgeSnapshot {
        let (phase, warning, dashboard_url, active_tunnel_kind) =
            self.inner
                .lock()
                .map_or((BridgePhase::Stopped, None, None, None), |guard| {
                    let dash = guard.handles.as_ref().and_then(|h| h.dashboard_url.clone());
                    let kind = guard
                        .handles
                        .as_ref()
                        .and_then(|h| h.tunnel.as_ref().map(ActiveTunnel::kind));
                    (guard.phase.clone(), guard.warning.clone(), dash, kind)
                });

        let config = self.registry.config_snapshot();
        let tunnel_kind = active_tunnel_kind.unwrap_or(config.tunnel.kind);
        let (manual_client_id, manual_client_secret) = self.auth.manual_oauth_credentials();

        BridgeSnapshot {
            phase,
            warning,
            mcp_url: self.state.mcp_endpoint_url(),
            dashboard_url,
            tunnel_kind,
            bearer_token: self.auth.bearer_token(),
            pairing_code: self.auth.pairing_code(),
            pairing_window_secs: self.auth.pairing_window_remaining_secs(),
            manual_client_id,
            manual_client_secret,
            tool_count: self.mcp.tool_count(),
            config_path: self.config_path.clone(),
            repos: config.repositories.clone(),
            config,
            pending_approvals: self.approvals.list_pending(),
            active_grants: self.approvals.list_active_grants(),
            reverts: self.reverts.list_recent(),
            sessions: self.mcp.active_sessions(),
            oauth_clients: self.auth.list_clients(),
            oauth_tokens: self.auth.list_active_tokens(),
            recent_audit: self.audit.recent(150),
        }
    }

    /// Registers a new local repository and persists `config.toml`.
    ///
    /// # Errors
    ///
    /// Returns [`localforge_core::CoreError`] if validation or saving fails.
    pub fn add_repo(
        &self,
        name: String,
        path: PathBuf,
        tier: PermissionTier,
        description: Option<String>,
    ) -> CoreResult<RepositoryConfig> {
        let repo = self.registry.add_repo(name, path, tier, description)?;
        self.mcp.notify_resources_changed();
        Ok(repo)
    }

    /// Updates a repository's enabled state, permission tier, and safety guards.
    ///
    /// # Errors
    ///
    /// Returns [`localforge_core::CoreError`] if the alias does not exist or saving fails.
    pub fn update_repo(
        &self,
        name: &str,
        enabled: Option<bool>,
        tier: Option<PermissionTier>,
        protect_env_files: Option<bool>,
        require_approval: Option<bool>,
    ) -> CoreResult<RepositoryConfig> {
        let repo =
            self.registry
                .update_repo(name, enabled, tier, protect_env_files, require_approval)?;
        self.mcp.notify_resources_changed();
        Ok(repo)
    }

    /// Removes a repository by alias and persists `config.toml`.
    ///
    /// # Errors
    ///
    /// Returns [`localforge_core::CoreError`] if the alias does not exist or saving fails.
    pub fn remove_repo(&self, name: &str) -> CoreResult<()> {
        self.registry.remove_repo(name)?;
        self.mcp.notify_resources_changed();
        Ok(())
    }

    /// Updates tunnel and server settings in `config.toml` (applied on next bridge start).
    ///
    /// # Errors
    ///
    /// Returns [`localforge_core::CoreError`] if saving fails.
    pub fn save_tunnel_and_server_settings(
        &self,
        tunnel: TunnelConfig,
        mcp_port: u16,
        dashboard_port: u16,
        dashboard_enabled: bool,
        timeout_secs: u64,
    ) -> CoreResult<()> {
        let mut cfg = self.registry.config_snapshot();
        cfg.tunnel = tunnel;
        cfg.server.mcp_port = mcp_port;
        cfg.server.dashboard_port = dashboard_port;
        cfg.server.dashboard_enabled = dashboard_enabled;
        cfg.commands.timeout_secs = timeout_secs.clamp(5, 3600);
        cfg.save(&self.config_path)?;
        // Refresh the in-memory registry settings cleanly.
        self.registry
            .replace_settings(cfg.server, cfg.tunnel, cfg.commands)
    }

    /// Resolves a pending interactive approval request.
    pub fn resolve_approval(&self, id: Uuid, decision: ApprovalDecision) -> bool {
        self.approvals.resolve(id, decision)
    }

    /// Resolves a pending interactive approval request with an optional owner feedback note.
    pub fn resolve_approval_with_note(
        &self,
        id: Uuid,
        decision: ApprovalDecision,
        note: Option<String>,
    ) -> bool {
        self.approvals.resolve_with_note(id, decision, note)
    }

    /// Revokes an active 15-minute scoped session approval grant early.
    pub fn revoke_approval_grant(&self, id: Uuid) -> bool {
        self.approvals.revoke_grant(id)
    }

    /// Restores a mutated file from checkpoint `id` to its exact pre-mutation state
    /// and logs a `"revert:file"` audit event.
    ///
    /// # Errors
    ///
    /// Returns [`localforge_core::CoreError`] if the checkpoint does not exist,
    /// was already reverted, or fails sandbox/disk validation.
    pub fn revert_mutation(&self, id: Uuid) -> CoreResult<RevertSummary> {
        let summary = self.reverts.revert(id, &self.registry)?;
        self.audit.record(AuditEvent {
            id: Uuid::new_v4(),
            timestamp: Utc::now(),
            actor: "owner:local".to_owned(),
            action: "revert:file".to_owned(),
            repo: Some(summary.repo.clone()),
            summary: format!(
                "Reverted {} change on {}",
                summary.tool, summary.relative_path
            ),
            duration_ms: 0,
            outcome: AuditOutcome::Success,
            revert_id: None,
        });
        Ok(summary)
    }

    /// Creates an isolated Git worktree `<repo>/.localforge-worktrees/<slug>` on
    /// branch `lf/<slug>` and auto-registers `<repo>--wt-<slug>`.
    ///
    /// # Errors
    ///
    /// Returns a human-readable error message if `git worktree add` or registration fails.
    pub async fn create_worktree(&self, repo: &str, slug: &str) -> Result<String, String> {
        let val = create_managed_worktree(&self.registry, repo, slug, None).await?;
        self.mcp.notify_resources_changed();
        Ok(val
            .get("worktree_repo_alias")
            .and_then(serde_json::Value::as_str)
            .unwrap_or(slug)
            .to_owned())
    }

    /// Removes a managed Git worktree `<parent_repo>/.localforge-worktrees/<slug>`
    /// and unregisters `<parent_repo>--wt-<slug>`.
    ///
    /// # Errors
    ///
    /// Returns a human-readable error message if `git worktree remove` fails.
    pub async fn remove_worktree(&self, parent_repo: &str, slug: &str) -> Result<(), String> {
        let _ = remove_managed_worktree(&self.registry, parent_repo, slug).await?;
        self.mcp.notify_resources_changed();
        Ok(())
    }

    /// Rotates the persistent Bearer access token and saves it to `config.toml`.
    ///
    /// # Errors
    ///
    /// Returns [`localforge_core::CoreError`] if persisting the rotated token fails.
    pub fn rotate_bearer_token(&self) -> CoreResult<String> {
        let next = self.auth.rotate_bearer_token();
        self.registry.set_bearer_token(next.clone())?;
        Ok(next)
    }

    /// Rotates the local OAuth browser-consent pairing code.
    pub fn rotate_pairing_code(&self) -> String {
        self.auth.rotate_pairing_code()
    }

    /// Opens a one-shot auto-pairing window (in seconds) so the next OAuth consent
    /// redirects and approves automatically without typing the pairing code.
    pub fn open_pairing_window(&self, duration_secs: i64) {
        let _ = self.auth.open_pairing_window(duration_secs);
    }

    /// Closes any active auto-pairing window immediately.
    pub fn close_pairing_window(&self) {
        self.auth.close_pairing_window();
    }

    /// Revokes an OAuth 2.1 client and all of its issued tokens.
    pub fn revoke_oauth_client(&self, client_id: &str) -> bool {
        self.auth.revoke_client(client_id)
    }

    /// Terminates an active MCP session by ID.
    pub fn terminate_session(&self, session_id: &str) -> bool {
        self.mcp.terminate_session(session_id)
    }

    /// Returns the configuration file path.
    pub fn config_path(&self) -> &Path {
        &self.config_path
    }

    fn is_current_generation(&self, gen_id: u64) -> bool {
        self.inner.lock().is_ok_and(|g| g.generation == gen_id)
    }

    fn set_error_if_gen(&self, gen_id: u64, message: String) {
        if let Ok(mut guard) = self.inner.lock()
            && guard.generation == gen_id
        {
            guard.cancel_start = None;
            guard.phase = BridgePhase::Error(message);
        }
    }
}

/// Runs asynchronous health checks for local CLI tools (`git`, `gh`, `cloudflared`, `tailscale`)
/// with a strict per-tool timeout so hung CLIs never stall the doctor.
#[allow(clippy::too_many_lines)]
pub async fn run_toolchain_doctor() -> Vec<ToolCheck> {
    let check_timeout = std::time::Duration::from_secs(5);
    let specs = [
        ("git", vec!["--version"], "Required for Git tools"),
        (
            "gh",
            vec!["--version"],
            "Required for GitHub PR, Issue & Actions tools",
        ),
        (
            "tailscale",
            vec!["version"],
            "Optional for permanent *.ts.net URLs via Tailscale Funnel",
        ),
    ];

    let mut results = Vec::with_capacity(specs.len() + 2);
    for (bin, args, purpose) in specs {
        let mut cmd = tokio::process::Command::new(bin);
        cmd.args(&args).kill_on_drop(true);
        let out = tokio::time::timeout(check_timeout, cmd.output()).await;
        match out {
            Ok(Ok(output)) if output.status.success() => {
                let detail = String::from_utf8_lossy(&output.stdout)
                    .lines()
                    .next()
                    .unwrap_or("installed")
                    .trim()
                    .to_owned();
                results.push(ToolCheck {
                    name: bin.to_owned(),
                    installed: true,
                    detail,
                    purpose: purpose.to_owned(),
                });
            }
            Err(_) => results.push(ToolCheck {
                name: bin.to_owned(),
                installed: false,
                detail: "timed out (>5s)".to_owned(),
                purpose: purpose.to_owned(),
            }),
            _ => results.push(ToolCheck {
                name: bin.to_owned(),
                installed: false,
                detail: "not found on PATH".to_owned(),
                purpose: purpose.to_owned(),
            }),
        }
    }

    // Check both PATH and LocalForge's auto-managed cloudflared binary cache.
    if let Some(cf_bin) = find_existing_cloudflared(None).await {
        let mut cmd = tokio::process::Command::new(&cf_bin);
        cmd.arg("--version").kill_on_drop(true);
        let out = tokio::time::timeout(check_timeout, cmd.output()).await;
        let detail = out
            .ok()
            .and_then(Result::ok)
            .filter(|o| o.status.success())
            .map_or_else(
                || cf_bin.display().to_string(),
                |o| {
                    let ver = String::from_utf8_lossy(&o.stdout)
                        .lines()
                        .next()
                        .unwrap_or("installed")
                        .trim()
                        .to_owned();
                    if cf_bin.components().count() > 1 {
                        format!("{ver} (auto-managed)")
                    } else {
                        ver
                    }
                },
            );
        results.push(ToolCheck {
            name: "cloudflared".to_owned(),
            installed: true,
            detail,
            purpose: "Zero-account Cloudflare Quick & Named Tunnels".to_owned(),
        });
    } else {
        results.push(ToolCheck {
            name: "cloudflared".to_owned(),
            installed: false,
            detail: "will auto-download on bridge start".to_owned(),
            purpose: "Zero-account Cloudflare Quick & Named Tunnels".to_owned(),
        });
    }

    let mut gh_cmd = tokio::process::Command::new("gh");
    gh_cmd.args(["auth", "status"]).kill_on_drop(true);
    let gh_auth = tokio::time::timeout(check_timeout, gh_cmd.output()).await;
    let (installed, detail) = match gh_auth {
        Ok(Ok(out)) if out.status.success() => (true, "authenticated".to_owned()),
        Ok(Ok(_)) => (false, "not logged in (run `gh auth login`)".to_owned()),
        Err(_) => (false, "timed out (>5s)".to_owned()),
        Ok(Err(_)) => (false, "gh CLI unavailable".to_owned()),
    };
    results.push(ToolCheck {
        name: "gh auth".to_owned(),
        installed,
        detail,
        purpose: "GitHub API authentication".to_owned(),
    });

    results
}

/// Sends a real authenticated `initialize` + `tools/list` round-trip to `mcp_url`
/// to verify end-to-end reachability (including through public HTTPS tunnels).
#[allow(clippy::too_many_lines)]
pub async fn probe_mcp_endpoint(mcp_url: &str, bearer_token: &str) -> ProbeResult {
    let started = std::time::Instant::now();
    let client = match reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(15))
        .build()
    {
        Ok(c) => c,
        Err(err) => {
            return ProbeResult {
                ok: false,
                latency_ms: 0,
                tool_count: 0,
                detail: format!("HTTP client error: {err}"),
            };
        }
    };

    let init_resp = client
        .post(mcp_url)
        .bearer_auth(bearer_token)
        .json(&json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": {
                "protocolVersion": "2025-06-18",
                "clientInfo": { "name": "localforge-self-test", "version": env!("CARGO_PKG_VERSION") }
            }
        }))
        .send()
        .await;

    let session_id = match init_resp {
        Ok(resp) if resp.status().is_success() => resp
            .headers()
            .get("mcp-session-id")
            .and_then(|v| v.to_str().ok())
            .map(str::to_owned),
        Ok(resp) => {
            return ProbeResult {
                ok: false,
                latency_ms: u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX),
                tool_count: 0,
                detail: format!("initialize returned HTTP {}", resp.status()),
            };
        }
        Err(err) => {
            return ProbeResult {
                ok: false,
                latency_ms: u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX),
                tool_count: 0,
                detail: format!("unreachable: {err}"),
            };
        }
    };

    let mut list_req = client.post(mcp_url).bearer_auth(bearer_token).json(&json!({
        "jsonrpc": "2.0",
        "id": 2,
        "method": "tools/list"
    }));
    if let Some(sid) = &session_id {
        list_req = list_req.header("mcp-session-id", sid);
    }

    let list_resp = list_req.send().await;
    let latency_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);

    match list_resp {
        Ok(resp) if resp.status().is_success() => {
            let body: serde_json::Value = resp.json().await.unwrap_or(serde_json::Value::Null);
            let tool_count = body
                .pointer("/result/tools")
                .and_then(serde_json::Value::as_array)
                .map_or(0, Vec::len);
            if let Some(sid) = session_id {
                let _ = client
                    .delete(mcp_url)
                    .bearer_auth(bearer_token)
                    .header("mcp-session-id", sid)
                    .send()
                    .await;
            }
            let via = if mcp_url.starts_with("https://") {
                "public HTTPS tunnel"
            } else {
                "local HTTP"
            };
            ProbeResult {
                ok: true,
                latency_ms,
                tool_count,
                detail: format!("Verified via {via} · {tool_count} tools · {latency_ms}ms"),
            }
        }
        Ok(resp) => ProbeResult {
            ok: false,
            latency_ms,
            tool_count: 0,
            detail: format!("tools/list returned HTTP {}", resp.status()),
        },
        Err(err) => ProbeResult {
            ok: false,
            latency_ms,
            tool_count: 0,
            detail: format!("tools/list failed: {err}"),
        },
    }
}
