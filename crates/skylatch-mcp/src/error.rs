//! Structured JSON-RPC 2.0 and MCP error types.

use thiserror::Error;

use crate::protocol::JsonRpcError;

/// Standard JSON-RPC 2.0 error code for invalid JSON payloads.
pub const CODE_PARSE_ERROR: i32 = -32700;
/// Standard JSON-RPC 2.0 error code for malformed requests.
pub const CODE_INVALID_REQUEST: i32 = -32600;
/// Standard JSON-RPC 2.0 error code when a method does not exist.
pub const CODE_METHOD_NOT_FOUND: i32 = -32601;
/// Standard JSON-RPC 2.0 error code for invalid method parameters.
pub const CODE_INVALID_PARAMS: i32 = -32602;
/// Standard JSON-RPC 2.0 error code for unexpected internal server failures.
pub const CODE_INTERNAL_ERROR: i32 = -32603;

/// Convenience result alias for MCP operations.
pub type McpResult<T> = Result<T, McpError>;

/// Errors returned by MCP protocol parsing and tool/resource dispatch.
#[derive(Debug, Error)]
pub enum McpError {
    /// Failed to parse JSON input.
    #[error("parse error: {0}")]
    ParseError(String),

    /// The JSON-RPC request object was structurally invalid.
    #[error("invalid request: {0}")]
    InvalidRequest(String),

    /// The requested JSON-RPC method is not supported.
    #[error("method not found: {0}")]
    MethodNotFound(String),

    /// Method parameters failed validation or deserialization.
    #[error("invalid params: {0}")]
    InvalidParams(String),

    /// The requested tool, resource, or prompt does not exist.
    #[error("not found: {0}")]
    NotFound(String),

    /// An internal error occurred while executing a handler.
    #[error("internal error: {0}")]
    Internal(String),
}

impl McpError {
    /// Converts this error into a wire-format [`JsonRpcError`].
    pub fn to_json_rpc(&self) -> JsonRpcError {
        let code = match self {
            Self::ParseError(_) => CODE_PARSE_ERROR,
            Self::InvalidRequest(_) => CODE_INVALID_REQUEST,
            Self::MethodNotFound(_) => CODE_METHOD_NOT_FOUND,
            Self::InvalidParams(_) | Self::NotFound(_) => CODE_INVALID_PARAMS,
            Self::Internal(_) => CODE_INTERNAL_ERROR,
        };
        JsonRpcError {
            code,
            message: self.to_string(),
            data: None,
        }
    }
}
