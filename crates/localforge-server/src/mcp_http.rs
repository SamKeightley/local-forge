//! Public MCP Streamable HTTP transport and OAuth 2.1 authorization endpoints.

use std::convert::Infallible;
use std::fmt::Write as _;
use std::time::Duration;

use axum::extract::{Query, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{Html, IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use axum::{Form, Json, Router};
use chrono::Utc;
use futures_core::Stream;
use localforge_auth::{AuthStore, ClientRegistrationRequest};
use localforge_core::{AuditEvent, AuditOutcome};
use localforge_mcp::{JsonRpcRequest, JsonRpcResponse, McpError};
use serde::Deserialize;
use serde_json::{Value, json};
use tokio_stream::StreamExt as _;
use tokio_stream::wrappers::BroadcastStream;
use tower_http::cors::{Any, CorsLayer};
use tower_http::limit::RequestBodyLimitLayer;
use uuid::Uuid;

use crate::state::AppState;

/// Header carrying the stateful MCP session identifier.
const MCP_SESSION_HEADER: &str = "mcp-session-id";

/// Constructs the Axum [`Router`] for the public MCP + OAuth 2.1 listener.
pub fn build_mcp_router(state: AppState) -> Router {
    let cors = CorsLayer::new()
        .allow_origin(Any)
        .allow_methods(Any)
        .allow_headers(Any)
        .expose_headers([header::HeaderName::from_static(MCP_SESSION_HEADER)]);

    // Endpoints consumed by cross-origin browser MCP clients (discovery, token, /mcp).
    let cors_routes = Router::new()
        .route("/health", get(health))
        .route(
            "/.well-known/oauth-protected-resource",
            get(protected_resource_metadata),
        )
        .route(
            "/.well-known/oauth-protected-resource/mcp",
            get(protected_resource_metadata),
        )
        .route(
            "/.well-known/oauth-authorization-server",
            get(authorization_server_metadata),
        )
        .route(
            "/.well-known/openid-configuration",
            get(authorization_server_metadata),
        )
        .route("/oauth/token", post(oauth_token))
        .route(
            "/mcp",
            post(mcp_post)
                .get(mcp_sse_stream)
                .delete(mcp_delete_session),
        )
        .layer(cors);

    // Registration and interactive authorization do NOT advertise wildcard CORS so
    // arbitrary background browser tabs cannot silently register and poll /oauth/authorize.
    Router::new()
        .merge(cors_routes)
        .route("/oauth/register", post(oauth_register))
        .route(
            "/oauth/authorize",
            get(oauth_authorize_page).post(oauth_authorize_submit),
        )
        .layer(RequestBodyLimitLayer::new(8 * 1024 * 1024))
        .with_state(state)
}

async fn health(State(state): State<AppState>) -> impl IntoResponse {
    Json(json!({
        "status": "ok",
        "service": "localforge",
        "version": env!("CARGO_PKG_VERSION"),
        "tools": state.mcp.tool_count(),
        "repos": state.registry.list_enabled_repos().len(),
    }))
}

async fn protected_resource_metadata(State(state): State<AppState>) -> impl IntoResponse {
    Json(AuthStore::protected_resource_metadata(&state.public_url()))
}

async fn authorization_server_metadata(State(state): State<AppState>) -> impl IntoResponse {
    Json(AuthStore::authorization_server_metadata(
        &state.public_url(),
    ))
}

async fn oauth_register(
    State(state): State<AppState>,
    Json(req): Json<ClientRegistrationRequest>,
) -> Response {
    match state.auth.register_client(req) {
        Ok(registered) => {
            state.audit.record(AuditEvent {
                id: Uuid::new_v4(),
                timestamp: Utc::now(),
                actor: format!("oauth:{}", registered.client_name),
                action: "oauth:register".to_owned(),
                repo: None,
                summary: format!("Registered OAuth client {}", registered.client_id),
                duration_ms: 0,
                outcome: AuditOutcome::Success,
                revert_id: None,
            });
            (StatusCode::CREATED, Json(registered)).into_response()
        }
        Err(err) => (
            StatusCode::BAD_REQUEST,
            Json(json!({
                "error": err.oauth_code(),
                "error_description": err.to_string(),
            })),
        )
            .into_response(),
    }
}

#[derive(Debug, Deserialize)]
struct AuthorizeQuery {
    client_id: String,
    redirect_uri: String,
    #[serde(default = "default_code")]
    response_type: String,
    #[serde(default)]
    scope: String,
    #[serde(default)]
    state: String,
    #[serde(default)]
    code_challenge: String,
    #[serde(default)]
    code_challenge_method: String,
}

fn default_code() -> String {
    "code".to_owned()
}

async fn oauth_authorize_page(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<AuthorizeQuery>,
) -> Response {
    if query.response_type != "code" {
        return (
            StatusCode::BAD_REQUEST,
            Html(render_error_page("Only response_type=code is supported.")),
        )
            .into_response();
    }

    // Never auto-approve background cross-origin XHR/fetch requests; require a real
    // top-level browser navigation (or fall back to the manual Pairing Code form).
    let fetch_mode = headers.get("sec-fetch-mode").and_then(|v| v.to_str().ok());
    let is_cross_origin_fetch =
        headers.contains_key(header::ORIGIN) || fetch_mode.is_some_and(|m| m != "navigate");

    let auto_result = if is_cross_origin_fetch {
        Ok(None)
    } else {
        state.auth.try_auto_approve_authorization(
            &query.client_id,
            &query.redirect_uri,
            &query.code_challenge,
            &query.code_challenge_method,
            &query.scope,
        )
    };

    match auto_result {
        Ok(Some((code, client_name))) => {
            state.audit.record(AuditEvent {
                id: Uuid::new_v4(),
                timestamp: Utc::now(),
                actor: format!("oauth:{client_name}"),
                action: "oauth:auto_approve".to_owned(),
                repo: None,
                summary: format!(
                    "Auto-approved OAuth 2.1 connection for {client_name} during pairing window"
                ),
                duration_ms: 0,
                outcome: AuditOutcome::Success,
                revert_id: None,
            });
            let redirect = append_query_params(
                &query.redirect_uri,
                &[("code", &code), ("state", &query.state)],
            );
            Redirect::to(&redirect).into_response()
        }
        Ok(None) => match state.auth.validate_authorize_request(
            &query.client_id,
            &query.redirect_uri,
            &query.code_challenge,
            &query.code_challenge_method,
        ) {
            Ok(client_name) => {
                Html(render_consent_page(&client_name, &query, None)).into_response()
            }
            Err(err) => (
                StatusCode::BAD_REQUEST,
                Html(render_error_page(&err.to_string())),
            )
                .into_response(),
        },
        Err(err) => (
            StatusCode::BAD_REQUEST,
            Html(render_error_page(&err.to_string())),
        )
            .into_response(),
    }
}

#[derive(Debug, Deserialize)]
struct AuthorizeSubmitForm {
    client_id: String,
    redirect_uri: String,
    scope: String,
    state: String,
    code_challenge: String,
    code_challenge_method: String,
    pairing_code: String,
    decision: String,
}

async fn oauth_authorize_submit(
    State(state): State<AppState>,
    Form(form): Form<AuthorizeSubmitForm>,
) -> Response {
    if form.decision != "approve" {
        // Validate client_id and registered redirect_uri BEFORE redirecting so the
        // deny path cannot be abused as an unauthenticated open redirect (CWE-601).
        if let Err(err) = state.auth.validate_authorize_request(
            &form.client_id,
            &form.redirect_uri,
            &form.code_challenge,
            &form.code_challenge_method,
        ) {
            return (
                StatusCode::BAD_REQUEST,
                Html(render_error_page(&err.to_string())),
            )
                .into_response();
        }
        let redirect = append_query_params(
            &form.redirect_uri,
            &[
                ("error", "access_denied"),
                ("error_description", "User denied access"),
                ("state", &form.state),
            ],
        );
        return Redirect::to(&redirect).into_response();
    }

    match state.auth.approve_authorization(
        &form.client_id,
        &form.redirect_uri,
        &form.code_challenge,
        &form.code_challenge_method,
        &form.scope,
        &form.pairing_code,
    ) {
        Ok(code) => {
            state.audit.record(AuditEvent {
                id: Uuid::new_v4(),
                timestamp: Utc::now(),
                actor: format!("oauth:{}", form.client_id),
                action: "oauth:approve".to_owned(),
                repo: None,
                summary: "Owner approved OAuth 2.1 connection with pairing code".to_owned(),
                duration_ms: 0,
                outcome: AuditOutcome::Success,
                revert_id: None,
            });
            let redirect = append_query_params(
                &form.redirect_uri,
                &[("code", &code), ("state", &form.state)],
            );
            Redirect::to(&redirect).into_response()
        }
        Err(err) => {
            state.audit.record(AuditEvent {
                id: Uuid::new_v4(),
                timestamp: Utc::now(),
                actor: format!("oauth:{}", form.client_id),
                action: "oauth:approve".to_owned(),
                repo: None,
                summary: format!("Rejected OAuth consent: {err}"),
                duration_ms: 0,
                outcome: AuditOutcome::Denied,
                revert_id: None,
            });
            let query_view = AuthorizeQuery {
                client_id: form.client_id,
                redirect_uri: form.redirect_uri,
                response_type: "code".to_owned(),
                scope: form.scope,
                state: form.state,
                code_challenge: form.code_challenge,
                code_challenge_method: form.code_challenge_method,
            };
            (
                StatusCode::UNAUTHORIZED,
                Html(render_consent_page(
                    "MCP Cloud Client",
                    &query_view,
                    Some("Invalid pairing code. Copy the active code from your LocalForge terminal or Dashboard."),
                )),
            )
                .into_response()
        }
    }
}

#[derive(Debug, Deserialize)]
struct TokenForm {
    grant_type: String,
    #[serde(default)]
    code: Option<String>,
    #[serde(default)]
    client_id: Option<String>,
    #[serde(default)]
    client_secret: Option<String>,
    #[serde(default)]
    redirect_uri: Option<String>,
    #[serde(default)]
    code_verifier: Option<String>,
    #[serde(default)]
    refresh_token: Option<String>,
}

async fn oauth_token(State(state): State<AppState>, headers: HeaderMap, body: String) -> Response {
    let form: TokenForm = if let Ok(parsed) = serde_urlencoded::from_str::<TokenForm>(&body) {
        parsed
    } else if let Ok(parsed) = serde_json::from_str::<TokenForm>(&body) {
        parsed
    } else {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({
                "error": "invalid_request",
                "error_description": "token request body must be form-urlencoded or JSON",
            })),
        )
            .into_response();
    };

    let (basic_id, basic_secret) = extract_basic_auth(&headers);
    let effective_client_id = form.client_id.or(basic_id);
    let effective_client_secret = form.client_secret.or(basic_secret);

    let result = match form.grant_type.as_str() {
        "authorization_code" => {
            let (Some(code), Some(client_id), Some(redirect_uri)) = (
                form.code.as_deref(),
                effective_client_id.as_deref(),
                form.redirect_uri.as_deref(),
            ) else {
                return (
                    StatusCode::BAD_REQUEST,
                    Json(json!({
                        "error": "invalid_request",
                        "error_description": "code, client_id, and redirect_uri are required",
                    })),
                )
                    .into_response();
            };
            state.auth.exchange_authorization_code(
                code,
                client_id,
                effective_client_secret.as_deref(),
                redirect_uri,
                form.code_verifier.as_deref(),
            )
        }
        "refresh_token" => {
            let Some(refresh) = form.refresh_token.as_deref() else {
                return (
                    StatusCode::BAD_REQUEST,
                    Json(json!({
                        "error": "invalid_request",
                        "error_description": "refresh_token is required",
                    })),
                )
                    .into_response();
            };
            state
                .auth
                .exchange_refresh_token(refresh, effective_client_id.as_deref())
        }
        other => Err(localforge_auth::AuthError::UnsupportedGrantType(
            other.to_owned(),
        )),
    };

    match result {
        Ok(tokens) => (StatusCode::OK, Json(tokens)).into_response(),
        Err(err) => (
            StatusCode::BAD_REQUEST,
            Json(json!({
                "error": err.oauth_code(),
                "error_description": err.to_string(),
            })),
        )
            .into_response(),
    }
}

fn extract_basic_auth(headers: &HeaderMap) -> (Option<String>, Option<String>) {
    let Some(raw) = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
    else {
        return (None, None);
    };
    let Some(encoded) = raw
        .strip_prefix("Basic ")
        .or_else(|| raw.strip_prefix("basic "))
    else {
        return (None, None);
    };
    let Ok(bytes) =
        base64::Engine::decode(&base64::engine::general_purpose::STANDARD, encoded.trim())
    else {
        return (None, None);
    };
    let Ok(decoded) = String::from_utf8(bytes) else {
        return (None, None);
    };
    decoded.split_once(':').map_or((None, None), |(id, sec)| {
        (Some(id.to_owned()), Some(sec.to_owned()))
    })
}

async fn mcp_post(State(state): State<AppState>, headers: HeaderMap, body: String) -> Response {
    let Some(identity) = authenticate(&state, &headers) else {
        return unauthorized_response(&state);
    };

    let session_id = headers
        .get(MCP_SESSION_HEADER)
        .and_then(|v| v.to_str().ok())
        .map(str::to_owned);

    let parsed_json: Value = match serde_json::from_str(&body) {
        Ok(v) => v,
        Err(err) => {
            let resp =
                JsonRpcResponse::err(None, McpError::ParseError(err.to_string()).to_json_rpc());
            return (StatusCode::BAD_REQUEST, Json(resp)).into_response();
        }
    };

    match parsed_json {
        Value::Array(items) => {
            let mut responses = Vec::new();
            let mut minted_session = None;
            for item in items {
                match serde_json::from_value::<JsonRpcRequest>(item) {
                    Ok(req) => {
                        let outcome = state
                            .mcp
                            .dispatch(req, &identity.actor, session_id.as_deref())
                            .await;
                        if outcome.new_session_id.is_some() {
                            minted_session = outcome.new_session_id;
                        }
                        if let Some(resp) = outcome.response {
                            responses.push(resp);
                        }
                    }
                    Err(err) => {
                        responses.push(JsonRpcResponse::err(
                            None,
                            McpError::InvalidRequest(err.to_string()).to_json_rpc(),
                        ));
                    }
                }
            }

            if responses.is_empty() {
                return StatusCode::ACCEPTED.into_response();
            }
            let mut response = (StatusCode::OK, Json(responses)).into_response();
            attach_session_header(&mut response, minted_session.as_deref());
            response
        }
        single => match serde_json::from_value::<JsonRpcRequest>(single) {
            Ok(req) => {
                let outcome = state
                    .mcp
                    .dispatch(req, &identity.actor, session_id.as_deref())
                    .await;
                let mut response = outcome.response.map_or_else(
                    || StatusCode::ACCEPTED.into_response(),
                    |resp| (StatusCode::OK, Json(resp)).into_response(),
                );
                attach_session_header(&mut response, outcome.new_session_id.as_deref());
                response
            }
            Err(err) => {
                let resp = JsonRpcResponse::err(
                    None,
                    McpError::InvalidRequest(err.to_string()).to_json_rpc(),
                );
                (StatusCode::BAD_REQUEST, Json(resp)).into_response()
            }
        },
    }
}

async fn mcp_sse_stream(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if authenticate(&state, &headers).is_none() {
        return unauthorized_response(&state);
    }

    let stream = notification_sse_stream(state.mcp.subscribe_notifications());
    Sse::new(stream)
        .keep_alive(
            KeepAlive::new()
                .interval(Duration::from_secs(15))
                .text("ping"),
        )
        .into_response()
}

fn notification_sse_stream(
    rx: tokio::sync::broadcast::Receiver<localforge_mcp::JsonRpcNotification>,
) -> impl Stream<Item = Result<Event, Infallible>> {
    BroadcastStream::new(rx).filter_map(|item| {
        item.ok().and_then(|notif| {
            serde_json::to_string(&notif)
                .ok()
                .map(|payload| Ok(Event::default().event("message").data(payload)))
        })
    })
}

async fn mcp_delete_session(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if authenticate(&state, &headers).is_none() {
        return unauthorized_response(&state);
    }
    if let Some(sid) = headers
        .get(MCP_SESSION_HEADER)
        .and_then(|v| v.to_str().ok())
    {
        let _ = state.mcp.terminate_session(sid);
    }
    StatusCode::NO_CONTENT.into_response()
}

fn authenticate(state: &AppState, headers: &HeaderMap) -> Option<localforge_auth::AuthIdentity> {
    let raw = headers.get(header::AUTHORIZATION)?.to_str().ok()?;
    let token = raw
        .strip_prefix("Bearer ")
        .or_else(|| raw.strip_prefix("bearer "))?;
    state.auth.verify_bearer(token)
}

fn unauthorized_response(state: &AppState) -> Response {
    let metadata_url = format!(
        "{}/.well-known/oauth-protected-resource",
        state.public_url()
    );
    let www_auth = format!("Bearer resource_metadata=\"{metadata_url}\"");
    let mut response = (
        StatusCode::UNAUTHORIZED,
        Json(json!({
            "error": "unauthorized",
            "message": "Provide a valid OAuth 2.1 access token or LocalForge Bearer token.",
        })),
    )
        .into_response();
    if let Ok(val) = HeaderValue::from_str(&www_auth) {
        response.headers_mut().insert(header::WWW_AUTHENTICATE, val);
    }
    response
}

fn attach_session_header(response: &mut Response, session_id: Option<&str>) {
    if let Some(sid) = session_id
        && let Ok(val) = HeaderValue::from_str(sid)
    {
        response
            .headers_mut()
            .insert(header::HeaderName::from_static(MCP_SESSION_HEADER), val);
    }
}

fn append_query_params(base: &str, params: &[(&str, &str)]) -> String {
    let sep = if base.contains('?') { '&' } else { '?' };
    let encoded: Vec<String> = params
        .iter()
        .filter(|(_, v)| !v.is_empty())
        .map(|(k, v)| format!("{}={}", percent_encode(k), percent_encode(v)))
        .collect();
    if encoded.is_empty() {
        base.to_owned()
    } else {
        format!("{base}{sep}{}", encoded.join("&"))
    }
}

fn percent_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for byte in input.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            out.push(byte as char);
        } else {
            let _ = write!(out, "%{byte:02X}");
        }
    }
    out
}

fn escape_html(input: &str) -> String {
    input
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

fn render_error_page(message: &str) -> String {
    format!(
        "<!doctype html><html lang='en'><head><meta charset='utf-8'><title>LocalForge OAuth Error</title>\
         <style>body{{font-family:system-ui,sans-serif;background:#0b1020;color:#e6edf7;display:grid;place-items:center;min-height:100vh;margin:0}}\
         .card{{background:#131b31;border:1px solid #263356;border-radius:14px;padding:28px;max-width:440px}}\
         h1{{margin:0 0 12px;font-size:20px;color:#ff8a8a}}</style></head>\
         <body><div class='card'><h1>Authorization Error</h1><p>{}</p></div></body></html>",
        escape_html(message)
    )
}

fn render_consent_page(client_name: &str, q: &AuthorizeQuery, error: Option<&str>) -> String {
    let err_html = error
        .map(|e| format!("<div class='err'>{}</div>", escape_html(e)))
        .unwrap_or_default();
    let scope_display = if q.scope.trim().is_empty() {
        "mcp:tools mcp:resources"
    } else {
        &q.scope
    };
    format!(
        "<!doctype html><html lang='en'><head><meta charset='utf-8'>\
         <meta name='viewport' content='width=device-width,initial-scale=1'>\
         <title>Authorize {client} — LocalForge</title>\
         <style>\
         body{{font-family:system-ui,-apple-system,sans-serif;background:#090d16;color:#e8eefc;display:grid;place-items:center;min-height:100vh;margin:0;padding:16px}}\
         .card{{background:#111827;border:1px solid #243047;border-radius:16px;padding:30px;max-width:440px;width:100%;box-shadow:0 20px 60px rgba(0,0,0,.45)}}\
         .badge{{display:inline-block;background:#1d2b4a;color:#7dd3fc;padding:4px 10px;border-radius:999px;font-size:12px;font-weight:600;margin-bottom:12px}}\
         h1{{margin:0 0 8px;font-size:22px}}p{{color:#94a3b8;line-height:1.5;font-size:14px}}\
         label{{display:block;font-size:13px;font-weight:600;margin:16px 0 6px}}\
         input[type=text]{{width:100%;box-sizing:border-box;padding:11px 12px;border-radius:10px;border:1px solid #334155;background:#0b1220;color:#fff;font-family:ui-monospace,monospace;font-size:15px;letter-spacing:1px}}\
         .err{{background:#3b141a;border:1px solid #7f1d1d;color:#fecaca;padding:10px 12px;border-radius:10px;font-size:13px;margin:12px 0}}\
         .actions{{display:flex;gap:10px;margin-top:20px}}\
         button{{flex:1;padding:11px 14px;border-radius:10px;border:0;font-weight:600;cursor:pointer;font-size:14px}}\
         .approve{{background:#38bdf8;color:#082f49}}.deny{{background:#1e293b;color:#cbd5e1}}\
         code{{background:#1e293b;padding:2px 6px;border-radius:6px;font-size:12px}}\
         </style></head><body><div class='card'>\
         <div class='badge'>LocalForge OAuth 2.1</div>\
         <h1>Connect {client}?</h1>\
         <p><strong>{client}</strong> is requesting access to your LocalForge MCP server (scopes: <code>{scope}</code>).</p>\
         <p>Enter the local <strong>Pairing Code</strong> shown in your LocalForge terminal or Dashboard to verify you own this machine.</p>\
         {err_html}\
         <form method='POST' action='/oauth/authorize'>\
         <input type='hidden' name='client_id' value='{cid}'>\
         <input type='hidden' name='redirect_uri' value='{ruri}'>\
         <input type='hidden' name='scope' value='{scope}'>\
         <input type='hidden' name='state' value='{state}'>\
         <input type='hidden' name='code_challenge' value='{cc}'>\
         <input type='hidden' name='code_challenge_method' value='{ccm}'>\
         <label for='pairing_code'>Local Pairing Code</label>\
         <input id='pairing_code' name='pairing_code' type='text' placeholder='FORGE-XXXX-XXXX' autocomplete='off' required>\
         <div class='actions'>\
         <button class='deny' type='submit' name='decision' value='deny' formnovalidate>Deny</button>\
         <button class='approve' type='submit' name='decision' value='approve'>Approve Access</button>\
         </div></form></div></body></html>",
        client = escape_html(client_name),
        scope = escape_html(scope_display),
        cid = escape_html(&q.client_id),
        ruri = escape_html(&q.redirect_uri),
        state = escape_html(&q.state),
        cc = escape_html(&q.code_challenge),
        ccm = escape_html(&q.code_challenge_method),
    )
}
