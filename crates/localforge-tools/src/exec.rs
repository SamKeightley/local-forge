//! Safe, timeout-bounded, non-shell subprocess execution helpers with
//! streaming memory ceilings and sensitive environment variable scrubbing.

use std::path::Path;
use std::process::Stdio;
use std::time::{Duration, Instant};

use serde::Serialize;
use tokio::io::{AsyncRead, AsyncReadExt};
use tokio::process::Command;

/// Structured result of running an external command inside a sandboxed repository.
#[derive(Debug, Clone, Serialize)]
pub struct CommandOutput {
    /// Process exit code (`None` if terminated by signal or timeout).
    pub exit_code: Option<i32>,
    /// Whether the process exited with status `0`.
    pub success: bool,
    /// Whether the process was killed due to exceeding the configured timeout.
    pub timed_out: bool,
    /// Captured standard output (UTF-8 lossy, bounded by `max_output_bytes`).
    pub stdout: String,
    /// Captured standard error (UTF-8 lossy, bounded by `max_output_bytes`).
    pub stderr: String,
    /// Whether either stdout or stderr was truncated to fit `max_output_bytes`.
    pub truncated: bool,
    /// Wall-clock duration in milliseconds.
    pub duration_ms: u64,
}

/// Runs `program` directly with explicit `args` inside `cwd` (never via a shell).
///
/// Enforces `timeout_secs`, scrubs `LocalForge`-sensitive environment variables,
/// and streams stdout/stderr with a hard in-memory ceiling of `max_output_bytes`
/// per stream so verbose commands can never exhaust host RAM.
///
/// # Errors
///
/// Returns an error string if the process could not be spawned (for example,
/// when the binary is not installed or not on `PATH`).
pub async fn run_subprocess(
    program: &str,
    args: &[String],
    cwd: &Path,
    timeout_secs: u64,
    max_output_bytes: usize,
) -> Result<CommandOutput, String> {
    let started = Instant::now();

    let mut cmd = Command::new(program);
    cmd.args(args)
        .current_dir(cwd)
        .env_remove("CLOUDFLARE_TUNNEL_TOKEN")
        .env_remove("TUNNEL_TOKEN")
        .env_remove("LOCALFORGE_CONFIG")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);

    let mut child = cmd.spawn().map_err(|err| {
        if err.kind() == std::io::ErrorKind::NotFound {
            format!("executable '{program}' was not found on PATH")
        } else {
            format!("failed to start '{program}': {err}")
        }
    })?;

    let stdout_pipe = child.stdout.take();
    let stderr_pipe = child.stderr.take();

    let timeout = Duration::from_secs(timeout_secs.max(1));
    let cap = max_output_bytes.max(1024);

    let stdout_task = tokio::spawn(async move {
        match stdout_pipe {
            Some(pipe) => read_bounded_stream(pipe, cap).await,
            None => (Vec::new(), false),
        }
    });
    let stderr_task = tokio::spawn(async move {
        match stderr_pipe {
            Some(pipe) => read_bounded_stream(pipe, cap).await,
            None => (Vec::new(), false),
        }
    });

    let wait_result = tokio::time::timeout(timeout, child.wait()).await;
    let duration_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);

    match wait_result {
        Ok(Ok(status)) => {
            let (out_bytes, out_trunc) = stdout_task.await.unwrap_or_default();
            let (err_bytes, err_trunc) = stderr_task.await.unwrap_or_default();
            Ok(CommandOutput {
                exit_code: status.code(),
                success: status.success(),
                timed_out: false,
                stdout: format_captured(&out_bytes, out_trunc),
                stderr: format_captured(&err_bytes, err_trunc),
                truncated: out_trunc || err_trunc,
                duration_ms,
            })
        }
        Ok(Err(err)) => {
            stdout_task.abort();
            stderr_task.abort();
            Err(format!("failed while waiting for '{program}': {err}"))
        }
        Err(_) => {
            let _ = child.start_kill();
            let _ = tokio::time::timeout(Duration::from_secs(2), child.wait()).await;
            stdout_task.abort();
            stderr_task.abort();
            Ok(CommandOutput {
                exit_code: None,
                success: false,
                timed_out: true,
                stdout: String::new(),
                stderr: format!("command timed out after {timeout_secs}s and was terminated"),
                truncated: false,
                duration_ms,
            })
        }
    }
}

/// Reads up to `max_bytes` into memory and drains any remaining bytes into a
/// fixed stack buffer so the child process never deadlocks on a full OS pipe.
async fn read_bounded_stream<R: AsyncRead + Unpin>(
    mut reader: R,
    max_bytes: usize,
) -> (Vec<u8>, bool) {
    let mut captured = Vec::new();
    let mut truncated = false;
    let mut chunk = [0_u8; 8192];

    loop {
        match reader.read(&mut chunk).await {
            Ok(0) | Err(_) => break,
            Ok(n) => {
                if captured.len() < max_bytes {
                    let remaining = max_bytes - captured.len();
                    let to_copy = n.min(remaining);
                    captured.extend_from_slice(&chunk[..to_copy]);
                    if to_copy < n {
                        truncated = true;
                    }
                } else {
                    truncated = true;
                }
            }
        }
    }

    (captured, truncated)
}

fn format_captured(bytes: &[u8], truncated: bool) -> String {
    let mut text = String::from_utf8_lossy(bytes).into_owned();
    if truncated {
        text.push_str("\n... [output truncated]");
    }
    text
}
