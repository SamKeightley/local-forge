//! Wire-format JSON-RPC 2.0 and Model Context Protocol (MCP) data structures.

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Latest MCP protocol version preferred by this server.
pub const PREFERRED_PROTOCOL_VERSION: &str = "2025-06-18";

/// Supported MCP protocol revisions negotiated during `initialize`.
pub const SUPPORTED_PROTOCOL_VERSIONS: &[&str] = &["2025-06-18", "2025-03-26", "2024-11-05"];

/// JSON-RPC 2.0 request identifier (string or integer).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(untagged)]
pub enum RequestId {
    /// String identifier.
    String(String),
    /// Signed integer identifier.
    Number(i64),
}

/// Incoming JSON-RPC 2.0 request or notification message.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JsonRpcRequest {
    /// Protocol version marker (must be `"2.0"`).
    pub jsonrpc: String,
    /// Optional request ID (`None` indicates a JSON-RPC notification).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<RequestId>,
    /// Target MCP method name (e.g. `"tools/call"`).
    pub method: String,
    /// Optional JSON parameters object.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub params: Option<Value>,
}

/// Wire-format JSON-RPC 2.0 error payload.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JsonRpcError {
    /// Numeric JSON-RPC error code.
    pub code: i32,
    /// Human-readable error message.
    pub message: String,
    /// Optional structured error details.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data: Option<Value>,
}

/// Outgoing JSON-RPC 2.0 response envelope.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JsonRpcResponse {
    /// Always `"2.0"`.
    pub jsonrpc: String,
    /// Echoed request identifier (or `null` for parse errors).
    pub id: Option<RequestId>,
    /// Successful result payload.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result: Option<Value>,
    /// Error payload when the request failed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<JsonRpcError>,
}

impl JsonRpcResponse {
    /// Constructs a successful JSON-RPC 2.0 response.
    pub fn ok(id: Option<RequestId>, result: Value) -> Self {
        Self {
            jsonrpc: "2.0".to_owned(),
            id,
            result: Some(result),
            error: None,
        }
    }

    /// Constructs an error JSON-RPC 2.0 response.
    pub fn err(id: Option<RequestId>, error: JsonRpcError) -> Self {
        Self {
            jsonrpc: "2.0".to_owned(),
            id,
            result: None,
            error: Some(error),
        }
    }
}

/// Outgoing server-initiated JSON-RPC 2.0 notification pushed over Streamable HTTP SSE.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JsonRpcNotification {
    /// Always `"2.0"`.
    pub jsonrpc: String,
    /// Notification method (e.g. `"notifications/resources/list_changed"` or `"notifications/progress"`).
    pub method: String,
    /// Optional JSON parameters object.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub params: Option<Value>,
}

impl JsonRpcNotification {
    /// Constructs a new JSON-RPC 2.0 notification frame.
    pub fn new(method: impl Into<String>, params: Option<Value>) -> Self {
        Self {
            jsonrpc: "2.0".to_owned(),
            method: method.into(),
            params,
        }
    }
}

/// Client implementation identity sent during `initialize`.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ImplementationInfo {
    /// Client or server name.
    pub name: String,
    /// Client or server version string.
    #[serde(default)]
    pub version: String,
}

/// Parameters for the MCP `initialize` handshake.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InitializeParams {
    /// Protocol version requested by the client.
    pub protocol_version: String,
    /// Optional client identity metadata.
    #[serde(default)]
    pub client_info: Option<ImplementationInfo>,
    /// Client capabilities object (accepted permissively).
    #[serde(default)]
    pub capabilities: Value,
}

/// Server capability advertisement returned by `initialize`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ServerCapabilities {
    /// Advertises MCP Tool support.
    pub tools: Value,
    /// Advertises MCP Resource support.
    pub resources: Value,
    /// Advertises MCP Prompt support.
    pub prompts: Value,
}

/// Result payload returned for `initialize`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InitializeResult {
    /// Negotiated protocol version.
    pub protocol_version: String,
    /// Supported server capabilities.
    pub capabilities: ServerCapabilities,
    /// Server implementation name and version.
    pub server_info: ImplementationInfo,
    /// High-level instructions guiding cloud agents on how to use `LocalForge`.
    pub instructions: String,
}

/// Behavioral hints for an MCP tool as defined in MCP `2025-03-26`.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ToolAnnotations {
    /// Human-readable display title.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// `true` if the tool does not modify local or remote state.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub read_only_hint: Option<bool>,
    /// `true` if the tool may perform destructive updates.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub destructive_hint: Option<bool>,
    /// `true` if calling the tool repeatedly with the same arguments has no additional effect.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub idempotent_hint: Option<bool>,
    /// `true` if the tool interacts with external systems (e.g. GitHub).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub open_world_hint: Option<bool>,
}

/// Metadata and JSON Schema describing a callable MCP tool.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolDefinition {
    /// Unique tool name invoked via `tools/call`.
    pub name: String,
    /// Clear, agent-oriented description of what the tool does and when to use it.
    pub description: String,
    /// JSON Schema (`type: "object"`) describing tool input parameters.
    pub input_schema: Value,
    /// Optional MCP behavioral annotations.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub annotations: Option<ToolAnnotations>,
}

/// Parameters for `tools/call`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CallToolParams {
    /// Tool name to invoke.
    pub name: String,
    /// JSON arguments object passed to the tool.
    #[serde(default)]
    pub arguments: Value,
}

/// Content item returned inside a tool result or prompt message.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ContentBlock {
    /// Plain UTF-8 text or Markdown content.
    Text {
        /// The text payload.
        text: String,
    },
}

/// Result returned by a `tools/call` invocation.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CallToolResult {
    /// Ordered list of content blocks returned to the agent.
    pub content: Vec<ContentBlock>,
    /// Optional MCP `2025-06-18` typed structured JSON object mirroring the tool result.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub structured_content: Option<Value>,
    /// Whether the tool invocation resulted in a tool-level error.
    #[serde(default, skip_serializing_if = "is_false")]
    pub is_error: bool,
}

impl CallToolResult {
    /// Creates a successful single-text-block tool result.
    pub fn text(text: impl Into<String>) -> Self {
        Self {
            content: vec![ContentBlock::Text { text: text.into() }],
            structured_content: None,
            is_error: false,
        }
    }

    /// Creates a successful tool result serialized as both pretty JSON text and
    /// MCP `2025-06-18` `structuredContent` (when `value` is a JSON object).
    pub fn json(value: &Value) -> Self {
        let rendered = serde_json::to_string_pretty(value).unwrap_or_else(|_| value.to_string());
        Self {
            content: vec![ContentBlock::Text { text: rendered }],
            structured_content: value.is_object().then(|| value.clone()),
            is_error: false,
        }
    }

    /// Creates a tool-level error result (soft error visible to the agent).
    pub fn error(message: impl Into<String>) -> Self {
        Self {
            content: vec![ContentBlock::Text {
                text: message.into(),
            }],
            structured_content: None,
            is_error: true,
        }
    }
}

/// Static MCP Resource descriptor.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResourceDefinition {
    /// Unique resource URI (e.g. `localforge://repos`).
    pub uri: String,
    /// Short human-readable resource name.
    pub name: String,
    /// Description of the resource contents.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// Optional MIME type (e.g. `application/json`, `text/plain`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mime_type: Option<String>,
}

/// Parameterized MCP Resource template descriptor.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResourceTemplate {
    /// RFC 6570 URI template (e.g. `localforge://repo/{repo}/file/{path}`).
    pub uri_template: String,
    /// Short human-readable template name.
    pub name: String,
    /// Description of the templated resource.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// Optional MIME type.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mime_type: Option<String>,
}

/// Parameters for `resources/read`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReadResourceParams {
    /// Exact resource URI to read.
    pub uri: String,
}

/// Text content entry returned by `resources/read`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResourceContents {
    /// Resource URI.
    pub uri: String,
    /// MIME type of the resource payload.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mime_type: Option<String>,
    /// UTF-8 text contents.
    pub text: String,
}

/// Result payload returned by `resources/read`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReadResourceResult {
    /// One or more content blocks for the requested URI.
    pub contents: Vec<ResourceContents>,
}

/// Parameter specification for an MCP Prompt.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PromptArgument {
    /// Argument name.
    pub name: String,
    /// Description of the expected argument value.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// Whether the caller must provide this argument.
    #[serde(default)]
    pub required: bool,
}

/// Descriptor for a reusable MCP Prompt workflow.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PromptDefinition {
    /// Unique prompt identifier.
    pub name: String,
    /// Human- and agent-readable description.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// Expected prompt arguments.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub arguments: Vec<PromptArgument>,
}

/// Parameters for `prompts/get`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GetPromptParams {
    /// Prompt name to render.
    pub name: String,
    /// String key-value arguments supplied by the caller.
    #[serde(default)]
    pub arguments: serde_json::Map<String, Value>,
}

/// A single role-tagged message inside a rendered MCP Prompt.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PromptMessage {
    /// Conversation role (`"user"` or `"assistant"`).
    pub role: String,
    /// Message content block.
    pub content: ContentBlock,
}

/// Result payload returned by `prompts/get`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GetPromptResult {
    /// Optional summary description of the rendered prompt.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// Rendered prompt messages.
    pub messages: Vec<PromptMessage>,
}

#[allow(clippy::trivially_copy_pass_by_ref)]
const fn is_false(value: &bool) -> bool {
    !*value
}
