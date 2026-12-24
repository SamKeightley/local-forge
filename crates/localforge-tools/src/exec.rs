//! Safe, timeout-bounded, non-shell subprocess execution helpers.

use std::path::Path;
use std::process::Stdio;
use std::time::{Duration, Instant};

use serde::Serialize;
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
/// Enforces `timeout_secs` and truncates captured output to `max_output_bytes`.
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
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);

    let child = cmd.spawn().map_err(|err| {
        if err.kind() == std::io::ErrorKind::NotFound {
            format!("executable '{program}' was not found on PATH")
        } else {
            format!("failed to start '{program}': {err}")
        }
    })?;

    let timeout = Duration::from_secs(timeout_secs.max(1));
    let output_result = tokio::time::timeout(timeout, child.wait_with_output()).await;
    let duration_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);

    match output_result {
        Ok(Ok(output)) => {
            let (stdout, out_trunc) = decode_bounded(&output.stdout, max_output_bytes);
            let (stderr, err_trunc) = decode_bounded(&output.stderr, max_output_bytes);
            Ok(CommandOutput {
                exit_code: output.status.code(),
                success: output.status.success(),
                timed_out: false,
                stdout,
                stderr,
                truncated: out_trunc || err_trunc,
                duration_ms,
            })
        }
        Ok(Err(err)) => Err(format!("failed while waiting for '{program}': {err}")),
        Err(_) => Ok(CommandOutput {
            exit_code: None,
            success: false,
            timed_out: true,
            stdout: String::new(),
            stderr: format!("command timed out after {timeout_secs}s and was terminated"),
            truncated: false,
            duration_ms,
        }),
    }
}

fn decode_bounded(bytes: &[u8], max_bytes: usize) -> (String, bool) {
    if bytes.len() <= max_bytes {
        (String::from_utf8_lossy(bytes).into_owned(), false)
    } else {
        let slice = &bytes[..max_bytes];
        let mut text = String::from_utf8_lossy(slice).into_owned();
        text.push_str("\n... [output truncated]");
        (text, true)
    }
}
