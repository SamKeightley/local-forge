//! End-to-end integration tests for the MCP Streamable HTTP + OAuth 2.1 + Dashboard routers.

#![forbid(unsafe_code)]
#![allow(missing_docs)]

use axum::Router;
use axum::body::Body;
use axum::http::{Method, Request, StatusCode, header};
use localforge_auth::{AuthStore, generate_bearer_token};
use localforge_core::{
    ApprovalBroker, ApprovalDecision, AuditLog, Config, PermissionTier, RevertStore, TunnelKind,
    WorkspaceRegistry,
};
use localforge_server::{AppState, build_dashboard_router, build_mcp_router};
use localforge_tools::{build_mcp_server, build_mcp_server_with_reverts};
use serde_json::{Value, json};
use tokio_stream::StreamExt as _;
use tower::ServiceExt as _;

async fn body_json(body: Body) -> Value {
    let bytes = axum::body::to_bytes(body, 1024 * 1024)
        .await
        .unwrap_or_default();
    serde_json::from_slice(&bytes).unwrap_or(Value::Null)
}

async fn send_mcp(
    app: &Router,
    token: Option<&str>,
    session_id: Option<&str>,
    payload: &Value,
) -> axum::response::Response {
    let mut builder = Request::builder()
        .method(Method::POST)
        .uri("/mcp")
        .header(header::CONTENT_TYPE, "application/json");
    if let Some(tok) = token {
        builder = builder.header(header::AUTHORIZATION, format!("Bearer {tok}"));
    }
    if let Some(sid) = session_id {
        builder = builder.header("mcp-session-id", sid);
    }
    let req = builder.body(Body::from(payload.to_string()));
    assert!(req.is_ok());
    let Ok(req) = req else {
        return axum::response::Response::new(Body::empty());
    };
    let Ok(resp) = app.clone().oneshot(req).await;
    resp
}

#[tokio::test]
#[allow(clippy::too_many_lines)]
async fn mcp_http_auth_and_file_edit_workflow() {
    let dir = tempfile::tempdir().ok();
    assert!(dir.is_some());
    let Some(dir) = dir else { return };

    let registry = WorkspaceRegistry::new(Config::default(), None);
    assert!(
        registry
            .add_repo(
                "sample".to_owned(),
                dir.path().to_path_buf(),
                PermissionTier::Dev,
                None
            )
            .is_ok()
    );

    let audit = AuditLog::default();
    let approvals = ApprovalBroker::default();
    let token = generate_bearer_token();
    let auth = AuthStore::new(token.clone());
    let mcp = build_mcp_server(registry.clone(), audit.clone(), Some(approvals.clone()));
    let state = AppState::new(
        mcp,
        registry,
        auth,
        audit,
        approvals,
        "https://demo.trycloudflare.com",
        TunnelKind::CloudflareQuick,
    );
    let app = build_mcp_router(state);

    // 1. Unauthenticated /mcp returns 401 with RFC 9728 resource_metadata
    let unauth = send_mcp(
        &app,
        None,
        None,
        &json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": { "protocolVersion": "2025-03-26" } }),
    )
    .await;
    assert_eq!(unauth.status(), StatusCode::UNAUTHORIZED);
    let www = unauth
        .headers()
        .get(header::WWW_AUTHENTICATE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default();
    assert!(www.contains("https://demo.trycloudflare.com/.well-known/oauth-protected-resource"));

    // 2. Authenticated initialize mints an Mcp-Session-Id
    let init = send_mcp(
        &app,
        Some(&token),
        None,
        &json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": {
                "protocolVersion": "2025-03-26",
                "clientInfo": { "name": "test-agent", "version": "1.0" }
            }
        }),
    )
    .await;
    assert_eq!(init.status(), StatusCode::OK);
    let session_id = init
        .headers()
        .get("mcp-session-id")
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default()
        .to_owned();
    assert_ne!(session_id, "");

    // 3. Write and surgically edit a file via MCP tools
    let write_resp = send_mcp(
        &app,
        Some(&token),
        Some(&session_id),
        &json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "tools/call",
            "params": {
                "name": "write_file",
                "arguments": {
                    "repo": "sample",
                    "path": "hello.txt",
                    "content": "hello world\nline two\n"
                }
            }
        }),
    )
    .await;
    assert_eq!(write_resp.status(), StatusCode::OK);
    let write_json = body_json(write_resp.into_body()).await;
    assert_eq!(write_json.pointer("/result/isError"), None);

    let edit_resp = send_mcp(
        &app,
        Some(&token),
        Some(&session_id),
        &json!({
            "jsonrpc": "2.0",
            "id": 3,
            "method": "tools/call",
            "params": {
                "name": "edit_file",
                "arguments": {
                    "repo": "sample",
                    "path": "hello.txt",
                    "old_text": "hello world",
                    "new_text": "hello localforge"
                }
            }
        }),
    )
    .await;
    assert_eq!(edit_resp.status(), StatusCode::OK);
    let updated = std::fs::read_to_string(dir.path().join("hello.txt")).unwrap_or_default();
    assert!(updated.contains("hello localforge"));

    // 4. Atomic multi_edit applies multiple edits in a single tool call
    let multi_resp = send_mcp(
        &app,
        Some(&token),
        Some(&session_id),
        &json!({
            "jsonrpc": "2.0",
            "id": 4,
            "method": "tools/call",
            "params": {
                "name": "multi_edit",
                "arguments": {
                    "repo": "sample",
                    "path": "hello.txt",
                    "edits": [
                        { "old_text": "hello localforge", "new_text": "hello rust" },
                        { "old_text": "line two", "new_text": "line 2" }
                    ]
                }
            }
        }),
    )
    .await;
    assert_eq!(multi_resp.status(), StatusCode::OK);
    let after_multi = std::fs::read_to_string(dir.path().join("hello.txt")).unwrap_or_default();
    assert_eq!(after_multi, "hello rust\nline 2\n");
}

#[tokio::test]
async fn interactive_approval_blocks_until_dashboard_resolves() {
    let dir = tempfile::tempdir().ok();
    assert!(dir.is_some());
    let Some(dir) = dir else { return };

    let registry = WorkspaceRegistry::new(Config::default(), None);
    assert!(
        registry
            .add_repo(
                "guarded".to_owned(),
                dir.path().to_path_buf(),
                PermissionTier::Dev,
                None
            )
            .is_ok()
    );
    assert!(
        registry
            .update_repo("guarded", None, None, None, Some(true))
            .is_ok()
    );

    let audit = AuditLog::default();
    let approvals = ApprovalBroker::default();
    let token = generate_bearer_token();
    let auth = AuthStore::new(token.clone());
    let mcp = build_mcp_server(registry.clone(), audit.clone(), Some(approvals.clone()));
    let state = AppState::new(
        mcp,
        registry,
        auth,
        audit,
        approvals.clone(),
        "http://127.0.0.1:7878",
        TunnelKind::None,
    );

    let mcp_app = build_mcp_router(state.clone());
    let dash_app = build_dashboard_router(state);

    let call_task = tokio::spawn(async move {
        send_mcp(
            &mcp_app,
            Some(&token),
            None,
            &json!({
                "jsonrpc": "2.0",
                "id": 10,
                "method": "tools/call",
                "params": {
                    "name": "write_file",
                    "arguments": {
                        "repo": "guarded",
                        "path": "blocked.txt",
                        "content": "should not be written"
                    }
                }
            }),
        )
        .await
    });

    // Wait briefly for the pending approval to appear, then deny it via Dashboard API.
    tokio::time::sleep(std::time::Duration::from_millis(40)).await;
    let pending = approvals.list_pending();
    assert_eq!(pending.len(), 1);
    let deny_req = Request::builder()
        .method(Method::POST)
        .uri(format!("/api/approvals/{}", pending[0].id))
        .header(header::HOST, "127.0.0.1:7879")
        .header("x-localforge-dashboard", "1")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(
            json!({ "decision": ApprovalDecision::Deny }).to_string(),
        ));
    assert!(deny_req.is_ok());
    if let Ok(req) = deny_req {
        let Ok(resp) = dash_app.oneshot(req).await;
        assert_eq!(resp.status(), StatusCode::NO_CONTENT);
    }

    let mcp_resp = call_task.await;
    assert!(mcp_resp.is_ok());
    if let Ok(resp) = mcp_resp {
        let payload = body_json(resp.into_body()).await;
        assert_eq!(
            payload.pointer("/result/isError").and_then(Value::as_bool),
            Some(true)
        );
        assert!(!dir.path().join("blocked.txt").exists());
    }
}

#[tokio::test]
async fn dashboard_api_lists_and_updates_repos() {
    let dir = tempfile::tempdir().ok();
    assert!(dir.is_some());
    let Some(dir) = dir else { return };

    let registry = WorkspaceRegistry::new(Config::default(), None);
    let audit = AuditLog::default();
    let approvals = ApprovalBroker::default();
    let auth = AuthStore::new(generate_bearer_token());
    let mcp = build_mcp_server(registry.clone(), audit.clone(), Some(approvals.clone()));
    let state = AppState::new(
        mcp,
        registry,
        auth,
        audit,
        approvals,
        "http://127.0.0.1:7878",
        TunnelKind::None,
    );

    let dashboard = build_dashboard_router(state);

    let add_req = Request::builder()
        .method(Method::POST)
        .uri("/api/repos")
        .header(header::HOST, "127.0.0.1:7879")
        .header("x-localforge-dashboard", "1")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(
            json!({
                "name": "app",
                "path": dir.path().to_string_lossy(),
                "tier": "read-only"
            })
            .to_string(),
        ));
    assert!(add_req.is_ok());
    if let Ok(req) = add_req {
        let Ok(resp) = dashboard.clone().oneshot(req).await;
        assert_eq!(resp.status(), StatusCode::CREATED);
    }

    let overview_req = Request::builder()
        .method(Method::GET)
        .uri("/api/overview")
        .body(Body::empty());
    assert!(overview_req.is_ok());
    if let Ok(req) = overview_req {
        let Ok(resp) = dashboard.oneshot(req).await;
        assert_eq!(resp.status(), StatusCode::OK);
        let json = body_json(resp.into_body()).await;
        assert_eq!(
            json.pointer("/repos/0/name").and_then(Value::as_str),
            Some("app")
        );
    }
}

#[tokio::test]
async fn one_shot_pairing_window_auto_approves_then_closes() {
    let registry = WorkspaceRegistry::new(Config::default(), None);
    let audit = AuditLog::default();
    let approvals = ApprovalBroker::default();
    let auth = AuthStore::new(generate_bearer_token());
    let mcp = build_mcp_server(registry.clone(), audit.clone(), Some(approvals.clone()));
    let state = AppState::new(
        mcp,
        registry,
        auth.clone(),
        audit,
        approvals,
        "https://demo.trycloudflare.com",
        TunnelKind::CloudflareQuick,
    );
    let app = build_mcp_router(state);

    let reg = auth.register_client(localforge_auth::ClientRegistrationRequest {
        client_name: Some("Gemini".to_owned()),
        redirect_uris: vec!["https://gemini.google.com/oauth/callback".to_owned()],
        grant_types: vec![],
        response_types: vec![],
        token_endpoint_auth_method: None,
    });
    assert!(reg.is_ok());
    let Ok(reg) = reg else { return };

    // Open a 60-second one-shot auto-pairing window.
    let _ = auth.open_pairing_window(60);
    assert!(auth.pairing_window_remaining_secs().is_some());

    let uri = format!(
        "/oauth/authorize?client_id={}&redirect_uri=https%3A%2F%2Fgemini.google.com%2Foauth%2Fcallback&response_type=code&code_challenge=abc123&code_challenge_method=S256&state=xyz",
        reg.client_id
    );

    // First authorize request auto-approves with 303 redirect containing ?code=...
    let first_req = Request::builder()
        .method(Method::GET)
        .uri(&uri)
        .body(Body::empty());
    assert!(first_req.is_ok());
    if let Ok(req) = first_req {
        let Ok(resp) = app.clone().oneshot(req).await;
        assert_eq!(resp.status(), StatusCode::SEE_OTHER);
        let loc = resp
            .headers()
            .get(header::LOCATION)
            .and_then(|v| v.to_str().ok())
            .unwrap_or_default();
        assert!(loc.contains("code=lf_code_"));
        assert!(loc.contains("state=xyz"));
    }

    // Window was one-shot: second request must fall back to manual consent HTML (200 OK).
    assert!(auth.pairing_window_remaining_secs().is_none());
    let second_req = Request::builder()
        .method(Method::GET)
        .uri(&uri)
        .body(Body::empty());
    assert!(second_req.is_ok());
    if let Ok(req) = second_req {
        let Ok(resp) = app.oneshot(req).await;
        assert_eq!(resp.status(), StatusCode::OK);
    }
}

#[tokio::test]
async fn dashboard_blocks_dns_rebinding_and_csrf() {
    let registry = WorkspaceRegistry::new(Config::default(), None);
    let audit = AuditLog::default();
    let approvals = ApprovalBroker::default();
    let auth = AuthStore::new(generate_bearer_token());
    let mcp = build_mcp_server(registry.clone(), audit.clone(), Some(approvals.clone()));
    let state = AppState::new(
        mcp,
        registry,
        auth,
        audit,
        approvals,
        "http://127.0.0.1:7878",
        TunnelKind::None,
    );
    let dashboard = build_dashboard_router(state);

    // 1. DNS rebinding Host header is rejected with 403 Forbidden.
    let rebind = Request::builder()
        .method(Method::GET)
        .uri("/api/overview")
        .header(header::HOST, "evil.example:7879")
        .body(Body::empty());
    assert!(rebind.is_ok());
    if let Ok(req) = rebind {
        let Ok(resp) = dashboard.clone().oneshot(req).await;
        assert_eq!(resp.status(), StatusCode::FORBIDDEN);
    }

    // 2. Cross-origin Origin header is rejected with 403 Forbidden.
    let cross_origin = Request::builder()
        .method(Method::GET)
        .uri("/api/overview")
        .header(header::HOST, "127.0.0.1:7879")
        .header(header::ORIGIN, "https://attacker.example")
        .body(Body::empty());
    assert!(cross_origin.is_ok());
    if let Ok(req) = cross_origin {
        let Ok(resp) = dashboard.clone().oneshot(req).await;
        assert_eq!(resp.status(), StatusCode::FORBIDDEN);
    }

    // 3. Form/no-cors POST CSRF without X-LocalForge-Dashboard header is rejected.
    let csrf_rotate = Request::builder()
        .method(Method::POST)
        .uri("/api/auth/rotate-token")
        .header(header::HOST, "127.0.0.1:7879")
        .body(Body::empty());
    assert!(csrf_rotate.is_ok());
    if let Ok(req) = csrf_rotate {
        let Ok(resp) = dashboard.oneshot(req).await;
        assert_eq!(resp.status(), StatusCode::FORBIDDEN);
    }
}

#[tokio::test]
async fn oauth_deny_blocks_open_redirect_and_cross_origin_autopair() {
    let registry = WorkspaceRegistry::new(Config::default(), None);
    let audit = AuditLog::default();
    let approvals = ApprovalBroker::default();
    let auth = AuthStore::new(generate_bearer_token());
    let mcp = build_mcp_server(registry.clone(), audit.clone(), Some(approvals.clone()));
    let state = AppState::new(
        mcp,
        registry,
        auth.clone(),
        audit,
        approvals,
        "https://demo.trycloudflare.com",
        TunnelKind::CloudflareQuick,
    );
    let app = build_mcp_router(state);

    // 1. Unregistered client + phishing redirect_uri on decision=deny must return 400 (no redirect).
    let open_redir = Request::builder()
        .method(Method::POST)
        .uri("/oauth/authorize")
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .body(Body::from(
            "client_id=unknown&redirect_uri=https%3A%2F%2Fphishing.example%2F&scope=&state=1&code_challenge=abc&code_challenge_method=S256&pairing_code=&decision=deny",
        ));
    assert!(open_redir.is_ok());
    if let Ok(req) = open_redir {
        let Ok(resp) = app.clone().oneshot(req).await;
        assert_eq!(resp.status(), StatusCode::BAD_REQUEST);
    }

    // 2. Cross-origin fetch cannot steal the 1-click auto-pairing window.
    let reg = auth.register_client(localforge_auth::ClientRegistrationRequest {
        client_name: Some("Tab".to_owned()),
        redirect_uris: vec!["https://tab.example/cb".to_owned()],
        grant_types: vec![],
        response_types: vec![],
        token_endpoint_auth_method: None,
    });
    assert!(reg.is_ok());
    let Ok(reg) = reg else { return };
    let _ = auth.open_pairing_window(60);

    let uri = format!(
        "/oauth/authorize?client_id={}&redirect_uri=https%3A%2F%2Ftab.example%2Fcb&response_type=code&code_challenge=abc123&code_challenge_method=S256&state=xyz",
        reg.client_id
    );
    let fetch_req = Request::builder()
        .method(Method::GET)
        .uri(&uri)
        .header("sec-fetch-mode", "cors")
        .body(Body::empty());
    assert!(fetch_req.is_ok());
    if let Ok(req) = fetch_req {
        let Ok(resp) = app.oneshot(req).await;
        // Must NOT auto-approve (303); must fall back to manual consent HTML (200) and keep window intact.
        assert_eq!(resp.status(), StatusCode::OK);
        assert!(auth.pairing_window_remaining_secs().is_some());
    }
}

#[tokio::test]
async fn require_approval_fails_closed_without_broker_and_read_file_rejects_inverted_range() {
    let dir = tempfile::tempdir().ok();
    assert!(dir.is_some());
    let Some(dir) = dir else { return };
    assert!(std::fs::write(dir.path().join("notes.txt"), "line1\nline2\nline3\n").is_ok());

    let registry = WorkspaceRegistry::new(Config::default(), None);
    assert!(
        registry
            .add_repo(
                "strict".to_owned(),
                dir.path().to_path_buf(),
                PermissionTier::Dev,
                None
            )
            .is_ok()
    );
    assert!(
        registry
            .update_repo("strict", None, None, None, Some(true))
            .is_ok()
    );

    let audit = AuditLog::default();
    let token = generate_bearer_token();
    let auth = AuthStore::new(token.clone());
    // Intentionally pass approvals = None (simulating --no-dashboard or stdio).
    let mcp = build_mcp_server(registry.clone(), audit.clone(), None);
    let state = AppState::new(
        mcp,
        registry,
        auth,
        audit,
        ApprovalBroker::default(),
        "http://127.0.0.1:7878",
        TunnelKind::None,
    );
    let app = build_mcp_router(state);

    // Mutating write_file must fail closed.
    let write_resp = send_mcp(
        &app,
        Some(&token),
        None,
        &json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "tools/call",
            "params": {
                "name": "write_file",
                "arguments": { "repo": "strict", "path": "nope.txt", "content": "x" }
            }
        }),
    )
    .await;
    let payload = body_json(write_resp.into_body()).await;
    assert_eq!(
        payload.pointer("/result/isError").and_then(Value::as_bool),
        Some(true)
    );
    assert!(!dir.path().join("nope.txt").exists());

    // Inverted read_file range (end_line < start_line) must return clean error, never panic.
    let read_resp = send_mcp(
        &app,
        Some(&token),
        None,
        &json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "tools/call",
            "params": {
                "name": "read_file",
                "arguments": { "repo": "strict", "path": "notes.txt", "start_line": 3, "end_line": 1 }
            }
        }),
    )
    .await;
    assert_eq!(read_resp.status(), StatusCode::OK);
    let read_payload = body_json(read_resp.into_body()).await;
    assert_eq!(
        read_payload
            .pointer("/result/isError")
            .and_then(Value::as_bool),
        Some(true)
    );
}

#[tokio::test]
#[allow(clippy::too_many_lines)]
async fn diff_preview_session_grant_denial_note_and_file_revert_workflow() {
    let dir = tempfile::tempdir().ok();
    assert!(dir.is_some());
    let Some(dir) = dir else { return };
    let target_file = dir.path().join("lib.rs");
    assert!(std::fs::write(&target_file, "pub fn answer() -> u32 {\n    41\n}\n").is_ok());

    let registry = WorkspaceRegistry::new(Config::default(), None);
    assert!(
        registry
            .add_repo(
                "guarded".to_owned(),
                dir.path().to_path_buf(),
                PermissionTier::Dev,
                None
            )
            .is_ok()
    );
    assert!(
        registry
            .update_repo("guarded", None, None, None, Some(true))
            .is_ok()
    );

    let audit = AuditLog::default();
    let approvals = ApprovalBroker::default();
    let reverts = RevertStore::default();
    let token = generate_bearer_token();
    let auth = AuthStore::new(token.clone());
    let mcp = build_mcp_server_with_reverts(
        registry.clone(),
        audit.clone(),
        Some(approvals.clone()),
        reverts.clone(),
    );
    let state = AppState::new(
        mcp,
        registry,
        auth,
        audit,
        approvals.clone(),
        "http://127.0.0.1:7878",
        TunnelKind::None,
    )
    .with_reverts(reverts);

    let mcp_app = build_mcp_router(state.clone());
    let dash_app = build_dashboard_router(state);

    // 1. First edit_file generates a unified diff preview; deny with an owner note.
    let mcp_first = mcp_app.clone();
    let tok_first = token.clone();
    let first_task = tokio::spawn(async move {
        send_mcp(
            &mcp_first,
            Some(&tok_first),
            None,
            &json!({
                "jsonrpc": "2.0",
                "id": 101,
                "method": "tools/call",
                "params": {
                    "name": "edit_file",
                    "arguments": {
                        "repo": "guarded",
                        "path": "lib.rs",
                        "old_text": "    41",
                        "new_text": "    99"
                    }
                }
            }),
        )
        .await
    });

    tokio::time::sleep(std::time::Duration::from_millis(40)).await;
    let pending = approvals.list_pending();
    assert_eq!(pending.len(), 1);
    let preview = pending[0].preview_diff.as_deref().unwrap_or_default();
    assert!(preview.contains("-    41"));
    assert!(preview.contains("+    99"));

    let deny_req = Request::builder()
        .method(Method::POST)
        .uri(format!("/api/approvals/{}", pending[0].id))
        .header(header::HOST, "127.0.0.1:7879")
        .header("x-localforge-dashboard", "1")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(
            json!({
                "decision": ApprovalDecision::Deny,
                "note": "Use 42 instead of 99"
            })
            .to_string(),
        ));
    assert!(deny_req.is_ok());
    if let Ok(req) = deny_req {
        let Ok(resp) = dash_app.clone().oneshot(req).await;
        assert_eq!(resp.status(), StatusCode::NO_CONTENT);
    }

    if let Ok(resp) = first_task.await {
        let body = body_json(resp.into_body()).await;
        assert_eq!(
            body.pointer("/result/isError").and_then(Value::as_bool),
            Some(true)
        );
        let err_text = body
            .pointer("/result/content/0/text")
            .and_then(Value::as_str)
            .unwrap_or_default();
        assert!(err_text.contains("Use 42 instead of 99"));
    }

    // 2. Second edit_file approved with ApproveSession (15-minute grant).
    let mcp_second = mcp_app.clone();
    let tok_second = token.clone();
    let second_task = tokio::spawn(async move {
        send_mcp(
            &mcp_second,
            Some(&tok_second),
            None,
            &json!({
                "jsonrpc": "2.0",
                "id": 102,
                "method": "tools/call",
                "params": {
                    "name": "edit_file",
                    "arguments": {
                        "repo": "guarded",
                        "path": "lib.rs",
                        "old_text": "    41",
                        "new_text": "    42"
                    }
                }
            }),
        )
        .await
    });

    tokio::time::sleep(std::time::Duration::from_millis(40)).await;
    let pending2 = approvals.list_pending();
    assert_eq!(pending2.len(), 1);
    let session_req = Request::builder()
        .method(Method::POST)
        .uri(format!("/api/approvals/{}", pending2[0].id))
        .header(header::HOST, "127.0.0.1:7879")
        .header("x-localforge-dashboard", "1")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(
            json!({ "decision": ApprovalDecision::ApproveSession }).to_string(),
        ));
    assert!(session_req.is_ok());
    if let Ok(req) = session_req {
        let Ok(resp) = dash_app.clone().oneshot(req).await;
        assert_eq!(resp.status(), StatusCode::NO_CONTENT);
    }
    let _ = second_task.await;
    assert_eq!(
        std::fs::read_to_string(&target_file).unwrap_or_default(),
        "pub fn answer() -> u32 {\n    42\n}\n"
    );

    // 3. Third edit_file auto-approves immediately under the active 15m grant!
    let auto_resp = send_mcp(
        &mcp_app,
        Some(&token),
        None,
        &json!({
            "jsonrpc": "2.0",
            "id": 103,
            "method": "tools/call",
            "params": {
                "name": "edit_file",
                "arguments": {
                    "repo": "guarded",
                    "path": "lib.rs",
                    "old_text": "    42",
                    "new_text": "    43"
                }
            }
        }),
    )
    .await;
    assert_eq!(auto_resp.status(), StatusCode::OK);
    assert_eq!(
        std::fs::read_to_string(&target_file).unwrap_or_default(),
        "pub fn answer() -> u32 {\n    43\n}\n"
    );

    // 4. Revert the latest edit via Dashboard /api/reverts/{id} -> restores 42, then revoke grant.
    let ov_req = Request::builder()
        .method(Method::GET)
        .uri("/api/overview")
        .body(Body::empty());
    assert!(ov_req.is_ok());
    if let Ok(req) = ov_req {
        let Ok(resp) = dash_app.clone().oneshot(req).await;
        let ov = body_json(resp.into_body()).await;
        let latest_revert_id = ov
            .pointer("/recent_audit/0/revert_id")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();
        assert_ne!(latest_revert_id, "");

        let rev_req = Request::builder()
            .method(Method::POST)
            .uri(format!("/api/reverts/{latest_revert_id}"))
            .header(header::HOST, "127.0.0.1:7879")
            .header("x-localforge-dashboard", "1")
            .body(Body::empty());
        assert!(rev_req.is_ok());
        if let Ok(revert_http_req) = rev_req {
            let Ok(revert_http_resp) = dash_app.clone().oneshot(revert_http_req).await;
            assert_eq!(revert_http_resp.status(), StatusCode::OK);
        }
        assert_eq!(
            std::fs::read_to_string(&target_file).unwrap_or_default(),
            "pub fn answer() -> u32 {\n    42\n}\n"
        );

        let grant_id = ov
            .pointer("/active_grants/0/id")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();
        assert_ne!(grant_id, "");
        let revoke_req = Request::builder()
            .method(Method::DELETE)
            .uri(format!("/api/approvals/grants/{grant_id}"))
            .header(header::HOST, "127.0.0.1:7879")
            .header("x-localforge-dashboard", "1")
            .body(Body::empty());
        assert!(revoke_req.is_ok());
        if let Ok(revoke_http_req) = revoke_req {
            let Ok(revoke_http_resp) = dash_app.oneshot(revoke_http_req).await;
            assert_eq!(revoke_http_resp.status(), StatusCode::NO_CONTENT);
        }
    }
}

#[tokio::test]
#[allow(clippy::too_many_lines)]
async fn mcp_2025_06_18_structured_content_file_outline_and_live_sse_notifications() {
    let dir = tempfile::tempdir().ok();
    assert!(dir.is_some());
    let Some(dir) = dir else { return };
    assert!(
        std::fs::write(
            dir.path().join("engine.rs"),
            "pub struct Engine {\n    pub workers: usize,\n}\n\npub fn boot_engine() -> bool {\n    true\n}\n"
        )
        .is_ok()
    );

    let registry = WorkspaceRegistry::new(Config::default(), None);
    assert!(
        registry
            .add_repo(
                "core".to_owned(),
                dir.path().to_path_buf(),
                PermissionTier::ReadOnly,
                None
            )
            .is_ok()
    );

    let audit = AuditLog::default();
    let approvals = ApprovalBroker::default();
    let token = generate_bearer_token();
    let auth = AuthStore::new(token.clone());
    let mcp = build_mcp_server(registry.clone(), audit.clone(), Some(approvals.clone()));
    let state = AppState::new(
        mcp,
        registry,
        auth,
        audit,
        approvals,
        "http://127.0.0.1:7878",
        TunnelKind::None,
    );
    let mcp_app = build_mcp_router(state.clone());
    let dash_app = build_dashboard_router(state);

    // 1. Initialize negotiates 2025-06-18 and advertises listChanged capabilities.
    let init = send_mcp(
        &mcp_app,
        Some(&token),
        None,
        &json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": {
                "protocolVersion": "2025-06-18",
                "clientInfo": { "name": "gemini", "version": "2.5" }
            }
        }),
    )
    .await;
    assert_eq!(init.status(), StatusCode::OK);
    let init_json = body_json(init.into_body()).await;
    assert_eq!(
        init_json
            .pointer("/result/protocolVersion")
            .and_then(Value::as_str),
        Some("2025-06-18")
    );
    assert_eq!(
        init_json
            .pointer("/result/capabilities/resources/listChanged")
            .and_then(Value::as_bool),
        Some(true)
    );

    // 2. tools/list exposes all 34 tools; file_outline returns typed structuredContent.
    let list_resp = send_mcp(
        &mcp_app,
        Some(&token),
        None,
        &json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list" }),
    )
    .await;
    let list_json = body_json(list_resp.into_body()).await;
    assert_eq!(
        list_json
            .pointer("/result/tools")
            .and_then(Value::as_array)
            .map(Vec::len),
        Some(34)
    );

    let outline_resp = send_mcp(
        &mcp_app,
        Some(&token),
        None,
        &json!({
            "jsonrpc": "2.0",
            "id": 3,
            "method": "tools/call",
            "params": {
                "name": "file_outline",
                "arguments": { "repo": "core", "path": "engine.rs" }
            }
        }),
    )
    .await;
    let outline_json = body_json(outline_resp.into_body()).await;
    let symbols = outline_json
        .pointer("/result/structuredContent/symbols")
        .and_then(Value::as_array)
        .map_or(0, Vec::len);
    assert_eq!(symbols, 2);

    // 3. Open GET /mcp SSE stream and verify notifications/resources/list_changed arrives when repo updates.
    let sse_req = Request::builder()
        .method(Method::GET)
        .uri("/mcp")
        .header(header::AUTHORIZATION, format!("Bearer {token}"))
        .body(Body::empty());
    assert!(sse_req.is_ok());
    if let Ok(req) = sse_req {
        let Ok(sse_resp) = mcp_app.oneshot(req).await;
        assert_eq!(sse_resp.status(), StatusCode::OK);
        let mut data_stream = sse_resp.into_body().into_data_stream();

        let patch_req = Request::builder()
            .method(Method::PATCH)
            .uri("/api/repos/core")
            .header(header::HOST, "127.0.0.1:7879")
            .header("x-localforge-dashboard", "1")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(json!({ "require_approval": true }).to_string()));
        assert!(patch_req.is_ok());
        if let Ok(patch_http_req) = patch_req {
            let Ok(patch_http_resp) = dash_app.oneshot(patch_http_req).await;
            assert_eq!(patch_http_resp.status(), StatusCode::OK);
        }

        let next_chunk =
            tokio::time::timeout(std::time::Duration::from_secs(2), data_stream.next()).await;
        assert!(next_chunk.is_ok());
        let frame_bytes = next_chunk
            .ok()
            .flatten()
            .and_then(Result::ok)
            .unwrap_or_default();
        let frame_text = String::from_utf8_lossy(&frame_bytes);
        assert!(frame_text.contains("notifications/resources/list_changed"));
    }
}
