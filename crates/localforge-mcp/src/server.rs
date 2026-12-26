//! Stateful MCP JSON-RPC dispatcher, handler traits, and session tracking.

use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex, RwLock};
use std::time::Instant;

use chrono::{DateTime, Utc};
use localforge_core::{ApprovalBroker, AuditEvent, AuditLog, AuditOutcome, WorkspaceRegistry};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::sync::broadcast;
use uuid::Uuid;

use crate::error::{McpError, McpResult};
use crate::protocol::{
    CallToolParams, CallToolResult, GetPromptParams, GetPromptResult, ImplementationInfo,
    InitializeParams, InitializeResult, JsonRpcNotification, JsonRpcRequest, JsonRpcResponse,
    PREFERRED_PROTOCOL_VERSION, PromptDefinition, ReadResourceParams, ReadResourceResult,
    ResourceDefinition, ResourceTemplate, SUPPORTED_PROTOCOL_VERSIONS, ServerCapabilities,
    ToolDefinition,
};

/// Boxed `Send` future returned by dynamic MCP handlers.
pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// Contextual metadata and side-channel emitters passed into every tool execution.
#[derive(Debug, Clone)]
pub struct ToolContext {
    /// Authenticated caller identity (OAuth client name, Bearer token label, or `"stdio"`).
    pub actor: String,
    /// Optional MCP session identifier.
    pub session_id: Option<String>,
    /// Optional client-supplied `_meta.progressToken` for live progress notifications.
    pub progress_token: Option<Value>,
    revert_id: Arc<Mutex<Option<Uuid>>>,
    notifications: broadcast::Sender<JsonRpcNotification>,
}

impl ToolContext {
    /// Creates a fresh [`ToolContext`] bound to `notifications`.
    pub fn new(
        actor: String,
        session_id: Option<String>,
        progress_token: Option<Value>,
        notifications: broadcast::Sender<JsonRpcNotification>,
    ) -> Self {
        Self {
            actor,
            session_id,
            progress_token,
            revert_id: Arc::new(Mutex::new(None)),
            notifications,
        }
    }

    /// Associates a 1-click revert checkpoint ID with the resulting [`AuditEvent`].
    pub fn record_revert(&self, id: Uuid) {
        if let Ok(mut guard) = self.revert_id.lock() {
            *guard = Some(id);
        }
    }

    /// Consumes any recorded revert checkpoint ID after tool completion.
    pub fn take_revert_id(&self) -> Option<Uuid> {
        self.revert_id.lock().ok().and_then(|mut g| g.take())
    }

    /// Pushes an MCP `notifications/progress` frame to active SSE subscribers.
    pub fn emit_progress(&self, progress: f64, total: Option<f64>, message: impl Into<String>) {
        let token = self
            .progress_token
            .clone()
            .unwrap_or_else(|| json!("localforge-progress"));
        let mut payload = serde_json::Map::new();
        payload.insert("progressToken".to_owned(), token);
        payload.insert("progress".to_owned(), json!(progress));
        if let Some(tot) = total {
            payload.insert("total".to_owned(), json!(tot));
        }
        payload.insert("message".to_owned(), json!(message.into()));
        let _ = self.notifications.send(JsonRpcNotification::new(
            "notifications/progress",
            Some(Value::Object(payload)),
        ));
    }

    /// Broadcasts `notifications/resources/list_changed` to active SSE subscribers.
    pub fn notify_resources_changed(&self) {
        let _ = self.notifications.send(JsonRpcNotification::new(
            "notifications/resources/list_changed",
            None,
        ));
    }
}

/// Trait implemented by any callable MCP tool.
pub trait ToolHandler: Send + Sync {
    /// Returns the static MCP tool definition and JSON Schema.
    fn definition(&self) -> ToolDefinition;

    /// Computes an optional dry-run unified diff or command preview before
    /// interactive user approval is requested.
    fn preview(&self, _args: &Value) -> BoxFuture<'_, Option<String>> {
        Box::pin(async { None })
    }

    /// Executes the tool with parsed JSON arguments and caller context.
    fn call(&self, args: Value, ctx: ToolContext) -> BoxFuture<'_, CallToolResult>;
}

/// Trait providing MCP Resources and Resource Templates.
pub trait ResourceHandler: Send + Sync {
    /// Lists concrete MCP resources currently available.
    fn list_resources(&self) -> Vec<ResourceDefinition>;

    /// Lists parameterized MCP resource templates.
    fn list_templates(&self) -> Vec<ResourceTemplate>;

    /// Reads the contents of a specific resource URI.
    fn read_resource(&self, uri: &str) -> BoxFuture<'_, McpResult<ReadResourceResult>>;
}

/// Trait providing reusable MCP Prompts.
pub trait PromptHandler: Send + Sync {
    /// Lists all available workflow prompts.
    fn list_prompts(&self) -> Vec<PromptDefinition>;

    /// Renders a specific prompt with caller arguments.
    ///
    /// # Errors
    ///
    /// Returns [`McpError::NotFound`] if the prompt does not exist or
    /// [`McpError::InvalidParams`] if required arguments are missing.
    fn get_prompt(
        &self,
        name: &str,
        arguments: serde_json::Map<String, Value>,
    ) -> McpResult<GetPromptResult>;
}

/// Live metadata for an active MCP client session.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionInfo {
    /// Unique `Mcp-Session-Id` header value.
    pub id: String,
    /// Authenticated actor or OAuth client name.
    pub actor: String,
    /// Client implementation name reported during `initialize`.
    pub client_name: String,
    /// Negotiated MCP protocol version.
    pub protocol_version: String,
    /// UTC timestamp when the session was created.
    pub created_at: DateTime<Utc>,
    /// UTC timestamp of the most recent request in this session.
    pub last_seen_at: DateTime<Utc>,
}

/// Outcome of handling an incoming JSON-RPC payload.
#[derive(Debug)]
pub struct DispatchOutcome {
    /// Optional JSON-RPC response (`None` for notifications such as `notifications/initialized`).
    pub response: Option<JsonRpcResponse>,
    /// Newly minted `Mcp-Session-Id` when handling an `initialize` request.
    pub new_session_id: Option<String>,
}

/// Core MCP server routing JSON-RPC 2.0 requests to tools, resources, and prompts.
#[derive(Clone)]
pub struct McpServer {
    server_info: ImplementationInfo,
    instructions: String,
    tools: Arc<HashMap<String, Arc<dyn ToolHandler>>>,
    tool_order: Arc<Vec<String>>,
    resources: Option<Arc<dyn ResourceHandler>>,
    prompts: Option<Arc<dyn PromptHandler>>,
    sessions: Arc<RwLock<HashMap<String, SessionInfo>>>,
    notifications: broadcast::Sender<JsonRpcNotification>,
    audit: AuditLog,
    registry: Option<WorkspaceRegistry>,
    approvals: Option<ApprovalBroker>,
}

impl McpServer {
    /// Creates a new [`McpServer`] with the supplied handlers and shared audit log.
    pub fn new(
        name: impl Into<String>,
        version: impl Into<String>,
        instructions: impl Into<String>,
        handlers: Vec<Arc<dyn ToolHandler>>,
        resources: Option<Arc<dyn ResourceHandler>>,
        prompts: Option<Arc<dyn PromptHandler>>,
        audit: AuditLog,
    ) -> Self {
        let mut map = HashMap::with_capacity(handlers.len());
        let mut order = Vec::with_capacity(handlers.len());
        for handler in handlers {
            let def = handler.definition();
            order.push(def.name.clone());
            map.insert(def.name, handler);
        }
        let (notifications, _) = broadcast::channel(128);

        Self {
            server_info: ImplementationInfo {
                name: name.into(),
                version: version.into(),
            },
            instructions: instructions.into(),
            tools: Arc::new(map),
            tool_order: Arc::new(order),
            resources,
            prompts,
            sessions: Arc::new(RwLock::new(HashMap::new())),
            notifications,
            audit,
            registry: None,
            approvals: None,
        }
    }

    /// Subscribes to live server-to-client JSON-RPC notifications for Streamable HTTP SSE.
    pub fn subscribe_notifications(&self) -> broadcast::Receiver<JsonRpcNotification> {
        self.notifications.subscribe()
    }

    /// Broadcasts `notifications/resources/list_changed` to connected MCP clients
    /// (e.g. whenever repositories or permission tiers change in the UI).
    pub fn notify_resources_changed(&self) {
        let _ = self.notifications.send(JsonRpcNotification::new(
            "notifications/resources/list_changed",
            None,
        ));
    }

    /// Broadcasts `notifications/tools/list_changed` to connected MCP clients.
    pub fn notify_tools_changed(&self) {
        let _ = self.notifications.send(JsonRpcNotification::new(
            "notifications/tools/list_changed",
            None,
        ));
    }

    /// Attaches a [`WorkspaceRegistry`] so `require_approval = true` repositories
    /// fail closed even when no interactive [`ApprovalBroker`] UI is active.
    #[must_use]
    pub fn with_registry(mut self, registry: WorkspaceRegistry) -> Self {
        self.registry = Some(registry);
        self
    }

    /// Attaches a [`WorkspaceRegistry`] and [`ApprovalBroker`] so mutating tool
    /// calls on repositories with `require_approval = true` prompt the local owner.
    #[must_use]
    pub fn with_approval_broker(
        mut self,
        registry: WorkspaceRegistry,
        approvals: ApprovalBroker,
    ) -> Self {
        self.registry = Some(registry);
        self.approvals = Some(approvals);
        self
    }

    /// Returns a snapshot of currently active MCP sessions for monitoring.
    pub fn active_sessions(&self) -> Vec<SessionInfo> {
        self.sessions
            .read()
            .map(|guard| {
                let mut list: Vec<SessionInfo> = guard.values().cloned().collect();
                list.sort_by_key(|a| std::cmp::Reverse(a.last_seen_at));
                list
            })
            .unwrap_or_default()
    }

    /// Terminates and removes an MCP session by ID.
    pub fn terminate_session(&self, session_id: &str) -> bool {
        self.sessions
            .write()
            .is_ok_and(|mut guard| guard.remove(session_id).is_some())
    }

    /// Checks whether a session ID exists and refreshes its `last_seen_at` timestamp.
    pub fn touch_session(&self, session_id: &str) -> bool {
        self.sessions.write().is_ok_and(|mut guard| {
            if let Some(session) = guard.get_mut(session_id) {
                session.last_seen_at = Utc::now();
                true
            } else {
                false
            }
        })
    }

    /// Returns the number of registered MCP tools.
    pub fn tool_count(&self) -> usize {
        self.tools.len()
    }

    /// Dispatches a single [`JsonRpcRequest`] and returns the optional response
    /// plus any newly created session ID.
    #[allow(clippy::too_many_lines)]
    pub async fn dispatch(
        &self,
        request: JsonRpcRequest,
        actor: &str,
        session_id: Option<&str>,
    ) -> DispatchOutcome {
        if request.jsonrpc != "2.0" {
            return DispatchOutcome {
                response: Some(JsonRpcResponse::err(
                    request.id,
                    McpError::InvalidRequest("jsonrpc field must be '2.0'".to_owned())
                        .to_json_rpc(),
                )),
                new_session_id: None,
            };
        }

        if let Some(sid) = session_id {
            let _ = self.touch_session(sid);
        }

        // JSON-RPC notifications (no `id`) receive no response envelope.
        let is_notification = request.id.is_none();

        match request.method.as_str() {
            "initialize" => self.handle_initialize(request, actor),
            "notifications/initialized" | "notifications/cancelled" => DispatchOutcome {
                response: None,
                new_session_id: None,
            },
            "ping" => DispatchOutcome {
                response: if is_notification {
                    None
                } else {
                    Some(JsonRpcResponse::ok(request.id, json!({})))
                },
                new_session_id: None,
            },
            "tools/list" => {
                let defs: Vec<ToolDefinition> = self
                    .tool_order
                    .iter()
                    .filter_map(|name| self.tools.get(name).map(|h| h.definition()))
                    .collect();
                DispatchOutcome {
                    response: Some(JsonRpcResponse::ok(request.id, json!({ "tools": defs }))),
                    new_session_id: None,
                }
            }
            "tools/call" => {
                let response = self.handle_tool_call(request, actor, session_id).await;
                DispatchOutcome {
                    response: if is_notification {
                        None
                    } else {
                        Some(response)
                    },
                    new_session_id: None,
                }
            }
            "resources/list" => {
                let list = self
                    .resources
                    .as_ref()
                    .map(|h| h.list_resources())
                    .unwrap_or_default();
                DispatchOutcome {
                    response: Some(JsonRpcResponse::ok(
                        request.id,
                        json!({ "resources": list }),
                    )),
                    new_session_id: None,
                }
            }
            "resources/templates/list" => {
                let list = self
                    .resources
                    .as_ref()
                    .map(|h| h.list_templates())
                    .unwrap_or_default();
                DispatchOutcome {
                    response: Some(JsonRpcResponse::ok(
                        request.id,
                        json!({ "resourceTemplates": list }),
                    )),
                    new_session_id: None,
                }
            }
            "resources/read" => {
                let response = self.handle_resource_read(request, actor).await;
                DispatchOutcome {
                    response: if is_notification {
                        None
                    } else {
                        Some(response)
                    },
                    new_session_id: None,
                }
            }
            "prompts/list" => {
                let list = self
                    .prompts
                    .as_ref()
                    .map(|h| h.list_prompts())
                    .unwrap_or_default();
                DispatchOutcome {
                    response: Some(JsonRpcResponse::ok(request.id, json!({ "prompts": list }))),
                    new_session_id: None,
                }
            }
            "prompts/get" => {
                let response = self.handle_prompt_get(request);
                DispatchOutcome {
                    response: if is_notification {
                        None
                    } else {
                        Some(response)
                    },
                    new_session_id: None,
                }
            }
            other => DispatchOutcome {
                response: if is_notification {
                    None
                } else {
                    Some(JsonRpcResponse::err(
                        request.id,
                        McpError::MethodNotFound(other.to_owned()).to_json_rpc(),
                    ))
                },
                new_session_id: None,
            },
        }
    }

    fn handle_initialize(&self, request: JsonRpcRequest, actor: &str) -> DispatchOutcome {
        let params: InitializeParams = match request.params {
            Some(val) => match serde_json::from_value(val) {
                Ok(parsed) => parsed,
                Err(err) => {
                    return DispatchOutcome {
                        response: Some(JsonRpcResponse::err(
                            request.id,
                            McpError::InvalidParams(err.to_string()).to_json_rpc(),
                        )),
                        new_session_id: None,
                    };
                }
            },
            None => InitializeParams {
                protocol_version: PREFERRED_PROTOCOL_VERSION.to_owned(),
                client_info: None,
                capabilities: Value::Null,
            },
        };

        let negotiated = if SUPPORTED_PROTOCOL_VERSIONS.contains(&params.protocol_version.as_str())
        {
            params.protocol_version
        } else {
            PREFERRED_PROTOCOL_VERSION.to_owned()
        };

        let client_name = params
            .client_info
            .map(|c| {
                if c.version.is_empty() {
                    c.name
                } else {
                    format!("{} {}", c.name, c.version)
                }
            })
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| "unknown-client".to_owned());

        let max_sessions = 256_usize;
        let new_session_id = Uuid::new_v4().to_string();
        let now = Utc::now();
        let idle_cutoff = now - chrono::Duration::hours(24);
        if let Ok(mut guard) = self.sessions.write() {
            guard.retain(|_, info| info.last_seen_at > idle_cutoff);
            while guard.len() >= max_sessions {
                if let Some(oldest_key) = guard
                    .iter()
                    .min_by_key(|(_, info)| info.last_seen_at)
                    .map(|(k, _)| k.clone())
                {
                    guard.remove(&oldest_key);
                } else {
                    break;
                }
            }
            guard.insert(
                new_session_id.clone(),
                SessionInfo {
                    id: new_session_id.clone(),
                    actor: actor.to_owned(),
                    client_name: client_name.clone(),
                    protocol_version: negotiated.clone(),
                    created_at: now,
                    last_seen_at: now,
                },
            );
        }

        self.audit.record(AuditEvent {
            id: Uuid::new_v4(),
            timestamp: now,
            actor: actor.to_owned(),
            action: "mcp:initialize".to_owned(),
            repo: None,
            summary: format!("Session started for {client_name} (MCP {negotiated})"),
            duration_ms: 0,
            outcome: AuditOutcome::Success,
            revert_id: None,
        });

        let result = InitializeResult {
            protocol_version: negotiated,
            capabilities: ServerCapabilities {
                tools: json!({ "listChanged": true }),
                resources: json!({ "subscribe": false, "listChanged": true }),
                prompts: json!({ "listChanged": false }),
            },
            server_info: self.server_info.clone(),
            instructions: self.instructions.clone(),
        };

        let value = serde_json::to_value(result).unwrap_or(Value::Null);
        DispatchOutcome {
            response: Some(JsonRpcResponse::ok(request.id, value)),
            new_session_id: Some(new_session_id),
        }
    }

    async fn handle_tool_call(
        &self,
        request: JsonRpcRequest,
        actor: &str,
        session_id: Option<&str>,
    ) -> JsonRpcResponse {
        let Some(params_value) = request.params else {
            return JsonRpcResponse::err(
                request.id,
                McpError::InvalidParams("missing tools/call params".to_owned()).to_json_rpc(),
            );
        };

        let progress_token = params_value.pointer("/_meta/progressToken").cloned();

        let params: CallToolParams = match serde_json::from_value(params_value) {
            Ok(parsed) => parsed,
            Err(err) => {
                return JsonRpcResponse::err(
                    request.id,
                    McpError::InvalidParams(err.to_string()).to_json_rpc(),
                );
            }
        };

        let Some(handler) = self.tools.get(&params.name) else {
            return JsonRpcResponse::err(
                request.id,
                McpError::NotFound(format!("unknown tool '{}'", params.name)).to_json_rpc(),
            );
        };

        let repo_hint = params
            .arguments
            .get("repo")
            .and_then(Value::as_str)
            .map(str::to_owned);
        let arg_summary = summarize_args(&params.arguments);

        let started = Instant::now();
        if let Some(denied) = self
            .check_interactive_approval(
                handler.as_ref(),
                actor,
                &params.name,
                repo_hint.as_deref(),
                &params.arguments,
                &arg_summary,
                started,
            )
            .await
        {
            return JsonRpcResponse::ok(
                request.id,
                serde_json::to_value(denied).unwrap_or(Value::Null),
            );
        }

        let ctx = ToolContext::new(
            actor.to_owned(),
            session_id.map(str::to_owned),
            progress_token,
            self.notifications.clone(),
        );
        let tool_result = handler.call(params.arguments, ctx.clone()).await;
        let revert_id = if tool_result.is_error {
            None
        } else {
            ctx.take_revert_id()
        };
        let duration_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);

        let outcome = if tool_result.is_error {
            let first_text = tool_result
                .content
                .first()
                .map(|c| match c {
                    crate::protocol::ContentBlock::Text { text } => text.as_str(),
                })
                .unwrap_or_default();
            if first_text.contains("not permitted")
                || first_text.contains("denied by policy")
                || first_text.contains("denied by local owner")
                || first_text.contains("currently disabled")
            {
                AuditOutcome::Denied
            } else {
                AuditOutcome::Error
            }
        } else {
            AuditOutcome::Success
        };

        self.audit.record(AuditEvent {
            id: Uuid::new_v4(),
            timestamp: Utc::now(),
            actor: actor.to_owned(),
            action: format!("tool:{}", params.name),
            repo: repo_hint,
            summary: arg_summary,
            duration_ms,
            outcome,
            revert_id,
        });

        let value = serde_json::to_value(tool_result).unwrap_or(Value::Null);
        JsonRpcResponse::ok(request.id, value)
    }

    #[allow(clippy::too_many_arguments)]
    async fn check_interactive_approval(
        &self,
        handler: &dyn ToolHandler,
        actor: &str,
        tool_name: &str,
        repo_name: Option<&str>,
        raw_args: &Value,
        arg_summary: &str,
        started: Instant,
    ) -> Option<CallToolResult> {
        let is_read_only = handler
            .definition()
            .annotations
            .and_then(|a| a.read_only_hint)
            .unwrap_or(false);
        if is_read_only {
            return None;
        }
        let (Some(registry), Some(repo_name)) = (&self.registry, repo_name) else {
            return None;
        };
        let needs_approval = registry
            .list_repos()
            .iter()
            .any(|r| r.name == repo_name && r.enabled && r.require_approval);
        if !needs_approval {
            return None;
        }

        // Fail closed: never execute mutating tools on a `require_approval = true`
        // repository when no interactive approval broker (Dashboard/Desktop/TUI) is active.
        let Some(broker) = &self.approvals else {
            let duration_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
            self.audit.record(AuditEvent {
                id: Uuid::new_v4(),
                timestamp: Utc::now(),
                actor: actor.to_owned(),
                action: format!("tool:{tool_name}"),
                repo: Some(repo_name.to_owned()),
                summary: format!("Blocked (no active approval UI): {arg_summary}"),
                duration_ms,
                outcome: AuditOutcome::Denied,
                revert_id: None,
            });
            return Some(CallToolResult::error(
                "action was denied by policy: repository requires interactive approval, but no approval UI/dashboard is active",
            ));
        };

        let preview = handler.preview(raw_args).await;
        let outcome = broker
            .request_approval_with_preview(
                actor.to_owned(),
                tool_name.to_owned(),
                repo_name.to_owned(),
                arg_summary.to_owned(),
                preview,
            )
            .await;
        if outcome.allowed {
            return None;
        }

        let duration_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
        let err_msg = outcome.note.as_deref().map_or_else(
            || {
                "action was denied by policy (rejected or timed out in local approval prompt)"
                    .to_owned()
            },
            |note| format!("action was denied by local owner: {note}"),
        );
        self.audit.record(AuditEvent {
            id: Uuid::new_v4(),
            timestamp: Utc::now(),
            actor: actor.to_owned(),
            action: format!("tool:{tool_name}"),
            repo: Some(repo_name.to_owned()),
            summary: format!("Denied by owner: {arg_summary}"),
            duration_ms,
            outcome: AuditOutcome::Denied,
            revert_id: None,
        });
        Some(CallToolResult::error(err_msg))
    }

    async fn handle_resource_read(&self, request: JsonRpcRequest, actor: &str) -> JsonRpcResponse {
        let Some(handler) = &self.resources else {
            return JsonRpcResponse::err(
                request.id,
                McpError::NotFound("resources are not enabled".to_owned()).to_json_rpc(),
            );
        };

        let Some(params_value) = request.params else {
            return JsonRpcResponse::err(
                request.id,
                McpError::InvalidParams("missing resources/read params".to_owned()).to_json_rpc(),
            );
        };

        let params: ReadResourceParams = match serde_json::from_value(params_value) {
            Ok(parsed) => parsed,
            Err(err) => {
                return JsonRpcResponse::err(
                    request.id,
                    McpError::InvalidParams(err.to_string()).to_json_rpc(),
                );
            }
        };

        let started = Instant::now();
        match handler.read_resource(&params.uri).await {
            Ok(result) => {
                let duration_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
                self.audit.record(AuditEvent {
                    id: Uuid::new_v4(),
                    timestamp: Utc::now(),
                    actor: actor.to_owned(),
                    action: "resource:read".to_owned(),
                    repo: None,
                    summary: params.uri,
                    duration_ms,
                    outcome: AuditOutcome::Success,
                    revert_id: None,
                });
                JsonRpcResponse::ok(
                    request.id,
                    serde_json::to_value(result).unwrap_or(Value::Null),
                )
            }
            Err(err) => JsonRpcResponse::err(request.id, err.to_json_rpc()),
        }
    }

    fn handle_prompt_get(&self, request: JsonRpcRequest) -> JsonRpcResponse {
        let Some(handler) = &self.prompts else {
            return JsonRpcResponse::err(
                request.id,
                McpError::NotFound("prompts are not enabled".to_owned()).to_json_rpc(),
            );
        };

        let Some(params_value) = request.params else {
            return JsonRpcResponse::err(
                request.id,
                McpError::InvalidParams("missing prompts/get params".to_owned()).to_json_rpc(),
            );
        };

        let params: GetPromptParams = match serde_json::from_value(params_value) {
            Ok(parsed) => parsed,
            Err(err) => {
                return JsonRpcResponse::err(
                    request.id,
                    McpError::InvalidParams(err.to_string()).to_json_rpc(),
                );
            }
        };

        match handler.get_prompt(&params.name, params.arguments) {
            Ok(result) => JsonRpcResponse::ok(
                request.id,
                serde_json::to_value(result).unwrap_or(Value::Null),
            ),
            Err(err) => JsonRpcResponse::err(request.id, err.to_json_rpc()),
        }
    }
}

fn summarize_args(args: &Value) -> String {
    const MAX_SUMMARY_CHARS: usize = 512;
    let Some(map) = args.as_object() else {
        return String::new();
    };
    let mut parts = Vec::new();
    for (key, val) in map {
        if matches!(
            key.as_str(),
            "content" | "new_text" | "old_text" | "body" | "edits"
        ) {
            let len = val.to_string().len();
            parts.push(format!("{key}=<{len} bytes>"));
        } else {
            let rendered = match val {
                Value::String(s) => {
                    if s.chars().count() > 60 {
                        let prefix: String = s.chars().take(60).collect();
                        format!("\"{prefix}…\"")
                    } else {
                        format!("\"{s}\"")
                    }
                }
                other => {
                    let s = other.to_string();
                    if s.chars().count() > 80 {
                        let prefix: String = s.chars().take(80).collect();
                        format!("{prefix}…")
                    } else {
                        s
                    }
                }
            };
            parts.push(format!("{key}={rendered}"));
        }
    }
    let joined = parts.join(", ");
    if joined.chars().count() > MAX_SUMMARY_CHARS {
        let prefix: String = joined.chars().take(MAX_SUMMARY_CHARS).collect();
        format!("{prefix}…")
    } else {
        joined
    }
}
