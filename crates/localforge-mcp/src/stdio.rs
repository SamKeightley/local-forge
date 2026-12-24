//! Line-delimited JSON-RPC 2.0 MCP transport over `stdin` / `stdout`.
//!
//! Allows local IDE and desktop AI agents to connect directly to `LocalForge`
//! without starting an HTTP server or tunnel.

use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

use crate::error::{McpError, McpResult};
use crate::protocol::{JsonRpcRequest, JsonRpcResponse};
use crate::server::McpServer;

/// Runs the MCP server over standard input and standard output until EOF.
///
/// All diagnostic logging must be directed to `stderr` so `stdout` carries
/// strictly valid JSON-RPC 2.0 frames.
///
/// # Errors
///
/// Returns [`McpError::Internal`] if reading from `stdin` or writing to
/// `stdout` fails.
pub async fn run_stdio(server: McpServer) -> McpResult<()> {
    let stdin = tokio::io::stdin();
    let mut stdout = tokio::io::stdout();
    let mut lines = BufReader::new(stdin).lines();
    let mut active_session: Option<String> = None;

    while let Some(line) = lines
        .next_line()
        .await
        .map_err(|e| McpError::Internal(format!("stdin read error: {e}")))?
    {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }

        let response = match serde_json::from_str::<JsonRpcRequest>(trimmed) {
            Ok(req) => {
                let outcome = server
                    .dispatch(req, "stdio", active_session.as_deref())
                    .await;
                if let Some(sid) = outcome.new_session_id {
                    active_session = Some(sid);
                }
                outcome.response
            }
            Err(err) => Some(JsonRpcResponse::err(
                None,
                McpError::ParseError(err.to_string()).to_json_rpc(),
            )),
        };

        if let Some(resp) = response {
            let encoded = serde_json::to_string(&resp)
                .map_err(|e| McpError::Internal(format!("serialize response error: {e}")))?;
            stdout
                .write_all(encoded.as_bytes())
                .await
                .map_err(|e| McpError::Internal(format!("stdout write error: {e}")))?;
            stdout
                .write_all(b"\n")
                .await
                .map_err(|e| McpError::Internal(format!("stdout write error: {e}")))?;
            stdout
                .flush()
                .await
                .map_err(|e| McpError::Internal(format!("stdout flush error: {e}")))?;
        }
    }

    Ok(())
}
