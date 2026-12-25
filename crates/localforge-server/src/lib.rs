//! HTTP servers powering `LocalForge`:
//!
//! 1. **Public MCP & OAuth 2.1 Router** ([`build_mcp_router`]) — Serves the MCP
//!    Streamable HTTP endpoint (`/mcp`), RFC 9728 / RFC 8414 OAuth discovery,
//!    RFC 7591 Dynamic Client Registration, interactive pairing-code consent,
//!    and PKCE `S256` token exchange. This is the only listener exposed through
//!    a configured tunnel.
//! 2. **Local-Only Web Dashboard Router** ([`build_dashboard_router`]) — Bound
//!    strictly to `127.0.0.1`, providing visual repository management, live
//!    permission tier controls, pairing code & Bearer token management, OAuth
//!    client revocation, and a real-time SSE agent activity stream.

#![forbid(unsafe_code)]

pub mod controller;
pub mod dashboard;
pub mod mcp_http;
pub mod state;

pub use controller::{
    BridgeController, BridgePhase, BridgeSnapshot, ProbeResult, ToolCheck, probe_mcp_endpoint,
    run_toolchain_doctor,
};
pub use dashboard::build_dashboard_router;
pub use mcp_http::build_mcp_router;
pub use state::AppState;

/// Serves an Axum [`axum::Router`] on an already-bound [`tokio::net::TcpListener`].
///
/// # Errors
///
/// Returns an [`std::io::Error`] if the underlying HTTP server fails.
pub async fn serve(listener: tokio::net::TcpListener, router: axum::Router) -> std::io::Result<()> {
    axum::serve(listener, router).await
}
