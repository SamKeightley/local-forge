//! Line-delimited JSON-RPC 2.0 MCP transport over `stdin` / `stdout`.
//!
//! Allows local IDE and desktop AI agents to connect directly to `LocalForge`
//! without starting an HTTP server or tunnel.

use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};

use crate::error::{McpError, McpResult};
use crate::protocol::{JsonRpcRequest, JsonRpcResponse};
use crate::server::McpServer;

/// Maximum permitted byte length of a single line-delimited JSON-RPC frame over `stdio` (8 MiB).
const MAX_STDIO_LINE_BYTES: u64 = 8 * 1024 * 1024;

/// Runs the MCP server over standard input and standard output until EOF.
///
/// All diagnostic logging must be directed to `stderr` so `stdout` carries
/// strictly valid JSON-RPC 2.0 frames. Enforces an 8 MiB per-frame limit to
/// prevent unbounded memory growth on malformed input streams.
///
/// # Errors
///
/// Returns [`McpError::Internal`] if reading from `stdin` or writing to
/// `stdout` fails.
pub async fn run_stdio(server: McpServer) -> McpResult<()> {
    let mut reader = BufReader::new(tokio::io::stdin());
    let mut stdout = tokio::io::stdout();
    let mut active_session: Option<String> = None;
    let mut buf = Vec::new();

    loop {
        buf.clear();
        let read_bytes = (&mut reader)
            .take(MAX_STDIO_LINE_BYTES + 1)
            .read_until(b'\n', &mut buf)
            .await
            .map_err(|e| McpError::Internal(format!("stdin read error: {e}")))?;

        if read_bytes == 0 {
            break;
        }

        if u64::try_from(buf.len()).unwrap_or(u64::MAX) > MAX_STDIO_LINE_BYTES {
            // Drain until next newline so the stream recovers cleanly, and emit ParseError.
            let mut drain = Vec::new();
            while !buf.ends_with(b"\n") {
                drain.clear();
                let n = (&mut reader)
                    .take(64 * 1024)
                    .read_until(b'\n', &mut drain)
                    .await
                    .map_err(|e| McpError::Internal(format!("stdin drain error: {e}")))?;
                if n == 0 || drain.ends_with(b"\n") {
                    break;
                }
            }
            let err_resp = JsonRpcResponse::err(
                None,
                McpError::InvalidRequest("stdio JSON-RPC frame exceeded 8 MiB limit".to_owned())
                    .to_json_rpc(),
            );
            write_frame(&mut stdout, &err_resp).await?;
            continue;
        }

        let Ok(line) = std::str::from_utf8(&buf) else {
            let err_resp = JsonRpcResponse::err(
                None,
                McpError::ParseError("invalid UTF-8 in stdio JSON-RPC frame".to_owned())
                    .to_json_rpc(),
            );
            write_frame(&mut stdout, &err_resp).await?;
            continue;
        };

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
            write_frame(&mut stdout, &resp).await?;
        }
    }

    Ok(())
}

async fn write_frame(stdout: &mut tokio::io::Stdout, resp: &JsonRpcResponse) -> McpResult<()> {
    let encoded = serde_json::to_string(resp)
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
    Ok(())
}
