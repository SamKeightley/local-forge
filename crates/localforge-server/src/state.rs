//! Shared application state injected into both the MCP and Dashboard Axum routers.

use std::sync::{Arc, RwLock};

use localforge_auth::AuthStore;
use localforge_core::{ApprovalBroker, AuditLog, RevertStore, TunnelKind, WorkspaceRegistry};
use localforge_mcp::McpServer;

/// Shared state cloned across HTTP handlers.
#[derive(Clone)]
pub struct AppState {
    /// Core MCP protocol dispatcher and tool/resource/prompt registry.
    pub mcp: McpServer,
    /// Dynamic repository and permission policy registry.
    pub registry: WorkspaceRegistry,
    /// OAuth 2.1 + Bearer token authentication store.
    pub auth: AuthStore,
    /// Live ring-buffered audit log & broadcast channel.
    pub audit: AuditLog,
    /// Live human-in-the-loop approval broker for mutating agent actions.
    pub approvals: ApprovalBroker,
    /// Pre-mutation file snapshot store for 1-click Undo / Revert.
    pub reverts: RevertStore,
    /// Active public base URL (updated once the tunnel finishes starting).
    public_url: Arc<RwLock<String>>,
    /// Active tunnel kind label.
    tunnel_kind: TunnelKind,
}

impl AppState {
    /// Creates a new [`AppState`] with an initial `public_url` (such as `http://127.0.0.1:7878`).
    pub fn new(
        mcp: McpServer,
        registry: WorkspaceRegistry,
        auth: AuthStore,
        audit: AuditLog,
        approvals: ApprovalBroker,
        public_url: &str,
        tunnel_kind: TunnelKind,
    ) -> Self {
        Self {
            mcp,
            registry,
            auth,
            audit,
            approvals,
            reverts: RevertStore::default(),
            public_url: Arc::new(RwLock::new(public_url.trim_end_matches('/').to_owned())),
            tunnel_kind,
        }
    }

    /// Attaches a shared [`RevertStore`] used by mutating filesystem tools.
    #[must_use]
    pub fn with_reverts(mut self, reverts: RevertStore) -> Self {
        self.reverts = reverts;
        self
    }

    /// Returns the current public base URL without a trailing slash.
    pub fn public_url(&self) -> String {
        self.public_url
            .read()
            .map(|g| g.clone())
            .unwrap_or_default()
    }

    /// Updates the advertised public base URL after a tunnel finishes negotiating.
    pub fn set_public_url(&self, url: &str) {
        if let Ok(mut guard) = self.public_url.write() {
            url.trim_end_matches('/').clone_into(&mut guard);
        }
    }

    /// Returns the full MCP endpoint URL (`<public_url>/mcp`).
    pub fn mcp_endpoint_url(&self) -> String {
        format!("{}/mcp", self.public_url())
    }

    /// Returns the active [`TunnelKind`].
    pub const fn tunnel_kind(&self) -> TunnelKind {
        self.tunnel_kind
    }
}
