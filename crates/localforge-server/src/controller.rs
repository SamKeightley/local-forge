//! Shared in-process lifecycle controller for running the `LocalForge` MCP server,
//! optional local Web Dashboard, and pluggable HTTPS tunnel inside desktop and TUI apps.

use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use localforge_auth::{AuthStore, OAuthClientSummary, OAuthTokenSummary, generate_bearer_token};
use localforge_core::{
    ApprovalBroker, ApprovalDecision, AuditEvent, AuditLog, Config, CoreResult, PendingApproval,
    PermissionTier, RepositoryConfig, TunnelConfig, TunnelKind, WorkspaceRegistry,
};
use localforge_mcp::{McpServer, SessionInfo};
use localforge_tools::build_mcp_server;
use localforge_tunnel::{ActiveTunnel, start_tunnel};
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
}

/// Thread-safe bridge controller embedded directly in `localforge-desktop` and `localforge-tui`.
#[derive(Clone)]
pub struct BridgeController {
    config_path: PathBuf,
    registry: WorkspaceRegistry,
    auth: AuthStore,
    audit: AuditLog,
    approvals: ApprovalBroker,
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
        let auth = AuthStore::new(bearer_token);
        let mcp = build_mcp_server(registry.clone(), audit.clone(), Some(approvals.clone()));
        let state = AppState::new(
            mcp.clone(),
            registry.clone(),
            auth.clone(),
            audit.clone(),
            approvals.clone(),
            &initial_url,
            tunnel_kind,
        );

        Ok(Self {
            config_path,
            registry,
            auth,
            audit,
            approvals,
            mcp,
            state,
            inner: Arc::new(Mutex::new(Inner {
                phase: BridgePhase::Stopped,
                warning: None,
                handles: None,
            })),
        })
    }

    /// Starts the MCP HTTP listener, optional local Web Dashboard, and configured HTTPS tunnel.
    ///
    /// If the bridge is already running, this is a no-op.
    pub async fn start(&self) {
        {
            let Ok(mut guard) = self.inner.lock() else {
                return;
            };
            if matches!(guard.phase, BridgePhase::Running | BridgePhase::Starting) {
                return;
            }
            guard.phase = BridgePhase::Starting;
            guard.warning = None;
        }

        let cfg = self.registry.config_snapshot();
        let mcp_port = cfg.server.mcp_port;
        let dashboard_port = cfg.server.dashboard_port;
        let dashboard_enabled = cfg.server.dashboard_enabled;

        let initial_url = format!("http://127.0.0.1:{mcp_port}");
        self.state.set_public_url(&initial_url);

        let mcp_addr: SocketAddr = match format!("{}:{mcp_port}", cfg.server.mcp_host).parse() {
            Ok(addr) => addr,
            Err(err) => {
                self.set_error(format!("invalid MCP bind address: {err}"));
                return;
            }
        };

        let mcp_listener = match TcpListener::bind(mcp_addr).await {
            Ok(l) => l,
            Err(err) => {
                self.set_error(format!("failed to bind MCP port {mcp_addr}: {err}"));
                return;
            }
        };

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
                    self.set_error(format!("invalid dashboard bind address: {err}"));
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
                    self.set_error(format!("failed to bind dashboard port {dash_addr}: {err}"));
                    return;
                }
            }
        } else {
            (None, None)
        };

        let (tunnel, warning) = match start_tunnel(&cfg.tunnel, mcp_port).await {
            Ok(active) => {
                self.state.set_public_url(active.public_url());
                (Some(active), None)
            }
            Err(err) => {
                warn!(error = %err, "Tunnel unavailable; continuing on localhost HTTP");
                (None, Some(err.to_string()))
            }
        };

        if let Ok(mut guard) = self.inner.lock() {
            guard.phase = BridgePhase::Running;
            guard.warning = warning;
            guard.handles = Some(RunningHandles {
                mcp_task,
                dashboard_task,
                tunnel,
                dashboard_url,
            });
        }
    }

    /// Cleanly stops the HTTPS tunnel and all HTTP listeners.
    pub async fn stop(&self) {
        let taken = self.inner.lock().ok().and_then(|mut guard| {
            guard.phase = BridgePhase::Stopped;
            guard.warning = None;
            guard.handles.take()
        });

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

        BridgeSnapshot {
            phase,
            warning,
            mcp_url: self.state.mcp_endpoint_url(),
            dashboard_url,
            tunnel_kind,
            bearer_token: self.auth.bearer_token(),
            pairing_code: self.auth.pairing_code(),
            tool_count: self.mcp.tool_count(),
            config_path: self.config_path.clone(),
            repos: config.repositories.clone(),
            config,
            pending_approvals: self.approvals.list_pending(),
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
        self.registry.add_repo(name, path, tier, description)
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
        self.registry
            .update_repo(name, enabled, tier, protect_env_files, require_approval)
    }

    /// Removes a repository by alias and persists `config.toml`.
    ///
    /// # Errors
    ///
    /// Returns [`localforge_core::CoreError`] if the alias does not exist or saving fails.
    pub fn remove_repo(&self, name: &str) -> CoreResult<()> {
        self.registry.remove_repo(name)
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

    fn set_error(&self, message: String) {
        if let Ok(mut guard) = self.inner.lock() {
            guard.phase = BridgePhase::Error(message);
        }
    }
}

/// Runs asynchronous health checks for local CLI tools (`git`, `gh`, `cloudflared`, `tailscale`).
pub async fn run_toolchain_doctor() -> Vec<ToolCheck> {
    let specs = [
        ("git", vec!["--version"], "Required for Git tools"),
        (
            "gh",
            vec!["--version"],
            "Required for GitHub PR, Issue & Actions tools",
        ),
        (
            "cloudflared",
            vec!["--version"],
            "Zero-account Cloudflare Quick & Named Tunnels",
        ),
        (
            "tailscale",
            vec!["version"],
            "Permanent *.ts.net URLs via Tailscale Funnel",
        ),
    ];

    let mut results = Vec::with_capacity(specs.len() + 1);
    for (bin, args, purpose) in specs {
        let out = tokio::process::Command::new(bin).args(&args).output().await;
        match out {
            Ok(output) if output.status.success() => {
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
            _ => results.push(ToolCheck {
                name: bin.to_owned(),
                installed: false,
                detail: "not found on PATH".to_owned(),
                purpose: purpose.to_owned(),
            }),
        }
    }

    let gh_auth = tokio::process::Command::new("gh")
        .args(["auth", "status"])
        .output()
        .await;
    let (installed, detail) = match gh_auth {
        Ok(out) if out.status.success() => (true, "authenticated".to_owned()),
        Ok(_) => (false, "not logged in (run `gh auth login`)".to_owned()),
        Err(_) => (false, "gh CLI unavailable".to_owned()),
    };
    results.push(ToolCheck {
        name: "gh auth".to_owned(),
        installed,
        detail,
        purpose: "GitHub API authentication".to_owned(),
    });

    results
}
