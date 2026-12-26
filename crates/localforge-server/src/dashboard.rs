//! Local-only administration Web Dashboard (`127.0.0.1`) and REST/SSE control API.

use std::convert::Infallible;
use std::path::PathBuf;
use std::time::Duration;

use axum::extract::{Path, Request, State};
use axum::http::{HeaderValue, Method, StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{Html, IntoResponse, Response};
use axum::routing::{delete, get, patch, post};
use axum::{Json, Router};
use chrono::Utc;
use futures_core::Stream;
use localforge_core::{ApprovalDecision, AuditEvent, AuditOutcome, PermissionTier};
use serde::Deserialize;
use serde_json::json;
use tokio_stream::StreamExt as _;
use tokio_stream::wrappers::BroadcastStream;
use uuid::Uuid;

use crate::state::AppState;

const DASHBOARD_HTML: &str = include_str!("dashboard.html");

/// Custom request header required on all mutating `/api/*` dashboard requests
/// to defeat simple cross-site `<form>` and `no-cors` CSRF attacks.
pub const DASHBOARD_CSRF_HEADER: &str = "x-localforge-dashboard";

/// Builds the localhost-only administration Web Dashboard router.
///
/// Always bind this router strictly to `127.0.0.1` and never expose it through
/// a public tunnel. Enforces strict loopback `Host` validation (blocking DNS
/// rebinding), `Origin`/`Sec-Fetch-Site` verification, and a custom CSRF header
/// on all mutating `/api/*` endpoints.
pub fn build_dashboard_router(state: AppState) -> Router {
    Router::new()
        .route("/", get(index_page))
        .route("/api/overview", get(api_overview))
        .route("/api/repos", get(api_list_repos).post(api_add_repo))
        .route(
            "/api/repos/{name}",
            patch(api_update_repo).delete(api_remove_repo),
        )
        .route("/api/audit", get(api_audit_recent))
        .route("/api/events", get(api_audit_stream))
        .route("/api/approvals", get(api_list_approvals))
        .route("/api/approvals/{id}", post(api_resolve_approval))
        .route(
            "/api/approvals/grants/{id}",
            delete(api_revoke_approval_grant),
        )
        .route("/api/reverts/{id}", post(api_revert_mutation))
        .route("/api/auth/rotate-token", post(api_rotate_token))
        .route("/api/auth/rotate-pairing", post(api_rotate_pairing))
        .route("/api/oauth/clients/{client_id}", delete(api_revoke_client))
        .route("/api/oauth/tokens/{token_id}", delete(api_revoke_token))
        .route("/api/sessions/{session_id}", delete(api_terminate_session))
        .layer(middleware::from_fn(dashboard_security_guard))
        .with_state(state)
}

async fn dashboard_security_guard(req: Request, next: Next) -> Response {
    let headers = req.headers();

    // 1. Strict loopback Host header validation (blocks DNS rebinding attacks).
    if let Some(host_val) = headers.get(header::HOST)
        && !is_loopback_host_header(host_val)
    {
        return (
            StatusCode::FORBIDDEN,
            Json(json!({ "error": "forbidden: non-loopback Host header" })),
        )
            .into_response();
    }

    // 2. Reject any cross-origin Origin header.
    if let Some(origin_val) = headers.get(header::ORIGIN)
        && !is_loopback_origin_header(origin_val)
    {
        return (
            StatusCode::FORBIDDEN,
            Json(json!({ "error": "forbidden: cross-origin request blocked" })),
        )
            .into_response();
    }

    // 3. Reject cross-site Fetch Metadata requests.
    if let Some(sec_site) = headers.get("sec-fetch-site").and_then(|v| v.to_str().ok())
        && !matches!(sec_site, "same-origin" | "none")
    {
        return (
            StatusCode::FORBIDDEN,
            Json(json!({ "error": "forbidden: cross-site request blocked" })),
        )
            .into_response();
    }

    // 4. Require explicit custom header on all mutating /api/* endpoints (blocks form/no-cors CSRF).
    let is_mutating = matches!(
        *req.method(),
        Method::POST | Method::PATCH | Method::PUT | Method::DELETE
    );
    if is_mutating
        && req.uri().path().starts_with("/api/")
        && headers
            .get(DASHBOARD_CSRF_HEADER)
            .and_then(|v| v.to_str().ok())
            != Some("1")
    {
        return (
            StatusCode::FORBIDDEN,
            Json(json!({ "error": "forbidden: missing X-LocalForge-Dashboard CSRF header" })),
        )
            .into_response();
    }

    next.run(req).await
}

fn is_loopback_host_header(val: &HeaderValue) -> bool {
    let Ok(raw) = val.to_str() else {
        return false;
    };
    is_loopback_authority(raw.trim())
}

fn is_loopback_origin_header(val: &HeaderValue) -> bool {
    let Ok(raw) = val.to_str() else {
        return false;
    };
    let trimmed = raw.trim();
    let Some(authority) = trimmed
        .strip_prefix("http://")
        .or_else(|| trimmed.strip_prefix("https://"))
    else {
        return false;
    };
    is_loopback_authority(authority)
}

fn is_loopback_authority(authority: &str) -> bool {
    if authority.is_empty() || authority.contains(['/', '@', '?', '#']) {
        return false;
    }
    let (host, port_opt) =
        if let Some(bracket_end) = authority.strip_prefix('[').and_then(|s| s.find(']')) {
            let host_part = &authority[..=bracket_end + 1];
            let after = &authority[bracket_end + 2..];
            let port = if after.is_empty() {
                None
            } else if let Some(p) = after.strip_prefix(':') {
                Some(p)
            } else {
                return false;
            };
            (host_part, port)
        } else if let Some((h, p)) = authority.split_once(':') {
            (h, Some(p))
        } else {
            (authority, None)
        };

    if let Some(port) = port_opt
        && (port.is_empty() || port.parse::<u16>().is_err())
    {
        return false;
    }

    host.eq_ignore_ascii_case("localhost") || host == "127.0.0.1" || host == "[::1]"
}

async fn index_page() -> Html<&'static str> {
    Html(DASHBOARD_HTML)
}

async fn api_overview(State(state): State<AppState>) -> impl IntoResponse {
    Json(json!({
        "version": env!("CARGO_PKG_VERSION"),
        "public_url": state.public_url(),
        "mcp_url": state.mcp_endpoint_url(),
        "tunnel_kind": state.tunnel_kind(),
        "bearer_token": state.auth.bearer_token(),
        "pairing_code": state.auth.pairing_code(),
        "tool_count": state.mcp.tool_count(),
        "repos": state.registry.list_repos(),
        "sessions": state.mcp.active_sessions(),
        "oauth_clients": state.auth.list_clients(),
        "oauth_tokens": state.auth.list_active_tokens(),
        "pending_approvals": state.approvals.list_pending(),
        "active_grants": state.approvals.list_active_grants(),
        "reverts": state.reverts.list_recent(),
        "recent_audit": state.audit.recent(80),
    }))
}

async fn api_list_repos(State(state): State<AppState>) -> impl IntoResponse {
    Json(state.registry.list_repos())
}

#[derive(Debug, Deserialize)]
struct AddRepoRequest {
    name: String,
    path: String,
    #[serde(default)]
    tier: PermissionTier,
    #[serde(default)]
    description: Option<String>,
}

async fn api_add_repo(State(state): State<AppState>, Json(req): Json<AddRepoRequest>) -> Response {
    match state.registry.add_repo(
        req.name.trim().to_owned(),
        PathBuf::from(req.path.trim()),
        req.tier,
        req.description.filter(|s| !s.trim().is_empty()),
    ) {
        Ok(repo) => {
            state.mcp.notify_resources_changed();
            (StatusCode::CREATED, Json(repo)).into_response()
        }
        Err(err) => (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": err.to_string() })),
        )
            .into_response(),
    }
}

#[derive(Debug, Deserialize)]
struct UpdateRepoRequest {
    #[serde(default)]
    enabled: Option<bool>,
    #[serde(default)]
    tier: Option<PermissionTier>,
    #[serde(default)]
    protect_env_files: Option<bool>,
    #[serde(default)]
    require_approval: Option<bool>,
}

async fn api_update_repo(
    State(state): State<AppState>,
    Path(name): Path<String>,
    Json(req): Json<UpdateRepoRequest>,
) -> Response {
    match state.registry.update_repo(
        &name,
        req.enabled,
        req.tier,
        req.protect_env_files,
        req.require_approval,
    ) {
        Ok(repo) => {
            state.mcp.notify_resources_changed();
            (StatusCode::OK, Json(repo)).into_response()
        }
        Err(err) => (
            StatusCode::NOT_FOUND,
            Json(json!({ "error": err.to_string() })),
        )
            .into_response(),
    }
}

async fn api_remove_repo(State(state): State<AppState>, Path(name): Path<String>) -> Response {
    match state.registry.remove_repo(&name) {
        Ok(()) => {
            state.mcp.notify_resources_changed();
            StatusCode::NO_CONTENT.into_response()
        }
        Err(err) => (
            StatusCode::NOT_FOUND,
            Json(json!({ "error": err.to_string() })),
        )
            .into_response(),
    }
}

async fn api_audit_recent(State(state): State<AppState>) -> impl IntoResponse {
    Json(state.audit.recent(100))
}

async fn api_audit_stream(
    State(state): State<AppState>,
) -> Sse<impl Stream<Item = Result<Event, Infallible>>> {
    let audit_stream = BroadcastStream::new(state.audit.subscribe()).filter_map(|item| {
        item.ok().and_then(|event| {
            serde_json::to_string(&event)
                .ok()
                .map(|payload| Ok(Event::default().event("audit").data(payload)))
        })
    });
    let approval_stream = BroadcastStream::new(state.approvals.subscribe()).filter_map(|item| {
        item.ok().and_then(|event| {
            serde_json::to_string(&event)
                .ok()
                .map(|payload| Ok(Event::default().event("approval").data(payload)))
        })
    });

    let merged = audit_stream.merge(approval_stream);
    Sse::new(merged).keep_alive(
        KeepAlive::new()
            .interval(Duration::from_secs(15))
            .text("ping"),
    )
}

async fn api_list_approvals(State(state): State<AppState>) -> impl IntoResponse {
    Json(state.approvals.list_pending())
}

#[derive(Debug, Deserialize)]
struct ResolveApprovalRequest {
    decision: ApprovalDecision,
    #[serde(default)]
    note: Option<String>,
}

async fn api_resolve_approval(
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
    Json(req): Json<ResolveApprovalRequest>,
) -> StatusCode {
    if state
        .approvals
        .resolve_with_note(id, req.decision, req.note)
    {
        StatusCode::NO_CONTENT
    } else {
        StatusCode::NOT_FOUND
    }
}

async fn api_revoke_approval_grant(
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
) -> StatusCode {
    if state.approvals.revoke_grant(id) {
        StatusCode::NO_CONTENT
    } else {
        StatusCode::NOT_FOUND
    }
}

async fn api_revert_mutation(State(state): State<AppState>, Path(id): Path<Uuid>) -> Response {
    match state.reverts.revert(id, &state.registry) {
        Ok(summary) => {
            state.audit.record(AuditEvent {
                id: Uuid::new_v4(),
                timestamp: Utc::now(),
                actor: "owner:dashboard".to_owned(),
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
            (StatusCode::OK, Json(summary)).into_response()
        }
        Err(err) => (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": err.to_string() })),
        )
            .into_response(),
    }
}

async fn api_rotate_token(State(state): State<AppState>) -> Response {
    let token = state.auth.rotate_bearer_token();
    if let Err(err) = state.registry.set_bearer_token(token.clone()) {
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": err.to_string() })),
        )
            .into_response();
    }
    Json(json!({ "bearer_token": token })).into_response()
}

async fn api_rotate_pairing(State(state): State<AppState>) -> impl IntoResponse {
    let code = state.auth.rotate_pairing_code();
    Json(json!({ "pairing_code": code }))
}

async fn api_revoke_client(
    State(state): State<AppState>,
    Path(client_id): Path<String>,
) -> StatusCode {
    if state.auth.revoke_client(&client_id) {
        StatusCode::NO_CONTENT
    } else {
        StatusCode::NOT_FOUND
    }
}

async fn api_revoke_token(State(state): State<AppState>, Path(token_id): Path<Uuid>) -> StatusCode {
    if state.auth.revoke_token(token_id) {
        StatusCode::NO_CONTENT
    } else {
        StatusCode::NOT_FOUND
    }
}

async fn api_terminate_session(
    State(state): State<AppState>,
    Path(session_id): Path<String>,
) -> StatusCode {
    if state.mcp.terminate_session(&session_id) {
        StatusCode::NO_CONTENT
    } else {
        StatusCode::NOT_FOUND
    }
}
