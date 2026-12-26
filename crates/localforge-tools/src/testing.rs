//! Project ecosystem detection, automated test execution, and policy-guarded
//! development command execution.

use std::path::Path;
use std::sync::Arc;

use localforge_core::{Capability, WorkspaceRegistry};
use localforge_mcp::{
    BoxFuture, CallToolResult, ToolAnnotations, ToolContext, ToolDefinition, ToolHandler,
};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::exec::run_subprocess;

/// Detects development ecosystems present in `repo_root` (e.g. `rust`, `node`, `python`, `go`).
pub fn detect_ecosystems(repo_root: &Path) -> Vec<String> {
    let mut found = Vec::new();
    if repo_root.join("Cargo.toml").exists() {
        found.push("rust".to_owned());
    }
    if repo_root.join("package.json").exists() {
        if repo_root.join("pnpm-lock.yaml").exists() {
            found.push("pnpm".to_owned());
        } else if repo_root.join("yarn.lock").exists() {
            found.push("yarn".to_owned());
        } else if repo_root.join("bun.lock").exists() || repo_root.join("bun.lockb").exists() {
            found.push("bun".to_owned());
        } else {
            found.push("npm".to_owned());
        }
    }
    if repo_root.join("pyproject.toml").exists()
        || repo_root.join("pytest.ini").exists()
        || repo_root.join("requirements.txt").exists()
    {
        found.push("python".to_owned());
    }
    if repo_root.join("go.mod").exists() {
        found.push("go".to_owned());
    }
    if repo_root.join("Makefile").exists() {
        found.push("make".to_owned());
    }
    if repo_root.join("justfile").exists() || repo_root.join("Justfile").exists() {
        found.push("just".to_owned());
    }
    found
}

/// Returns all testing and command execution MCP tools.
pub fn tools(registry: WorkspaceRegistry) -> Vec<Arc<dyn ToolHandler>> {
    vec![
        Arc::new(DetectProjectTool {
            registry: registry.clone(),
        }),
        Arc::new(RunTestsTool {
            registry: registry.clone(),
        }),
        Arc::new(RunCommandTool { registry }),
    ]
}

#[derive(Debug, Deserialize)]
struct DetectProjectArgs {
    repo: String,
}

struct DetectProjectTool {
    registry: WorkspaceRegistry,
}

impl ToolHandler for DetectProjectTool {
    fn definition(&self) -> ToolDefinition {
        ToolDefinition {
            name: "detect_project".to_owned(),
            description: "Inspect a repository to detect its programming ecosystems, manifest files, and recommended test/lint commands.".to_owned(),
            input_schema: json!({
                "type": "object",
                "required": ["repo"],
                "properties": {
                    "repo": { "type": "string", "description": "Registered repository name." }
                },
                "additionalProperties": false
            }),
            annotations: Some(ToolAnnotations {
                title: Some("Detect Project Ecosystem".to_owned()),
                read_only_hint: Some(true),
                destructive_hint: Some(false),
                idempotent_hint: Some(true),
                open_world_hint: Some(false),
            }),
        }
    }

    fn call(&self, args: Value, _ctx: ToolContext) -> BoxFuture<'_, CallToolResult> {
        Box::pin(async move {
            let parsed: DetectProjectArgs = match serde_json::from_value(args) {
                Ok(v) => v,
                Err(err) => return CallToolResult::error(format!("invalid arguments: {err}")),
            };

            let (repo, sandbox) = match self.registry.authorize(&parsed.repo, Capability::ReadFiles)
            {
                Ok(v) => v,
                Err(err) => return CallToolResult::error(err.to_string()),
            };

            let ecosystems = detect_ecosystems(sandbox.root());
            let mut suggested_commands = Vec::new();
            for eco in &ecosystems {
                match eco.as_str() {
                    "rust" => {
                        suggested_commands.push("cargo test");
                        suggested_commands.push("cargo clippy --all-targets");
                        suggested_commands.push("cargo fmt --check");
                    }
                    "pnpm" => suggested_commands.push("pnpm test"),
                    "yarn" => suggested_commands.push("yarn test"),
                    "bun" => suggested_commands.push("bun test"),
                    "npm" => suggested_commands.push("npm test"),
                    "python" => suggested_commands.push("pytest"),
                    "go" => suggested_commands.push("go test ./..."),
                    _ => {}
                }
            }

            CallToolResult::json(&json!({
                "repo": repo.name,
                "tier": repo.tier,
                "ecosystems": ecosystems,
                "suggested_commands": suggested_commands,
            }))
        })
    }
}

#[derive(Debug, Deserialize)]
struct RunTestsArgs {
    repo: String,
    #[serde(default)]
    ecosystem: Option<String>,
    #[serde(default)]
    filter: Option<String>,
    #[serde(default)]
    extra_args: Vec<String>,
}

struct RunTestsTool {
    registry: WorkspaceRegistry,
}

impl ToolHandler for RunTestsTool {
    fn definition(&self) -> ToolDefinition {
        ToolDefinition {
            name: "run_tests".to_owned(),
            description: "Run the repository's test suite (auto-detecting Rust/Cargo, npm/pnpm/yarn/bun, pytest, or Go, or using an explicit ecosystem and optional test filter).".to_owned(),
            input_schema: json!({
                "type": "object",
                "required": ["repo"],
                "properties": {
                    "repo": { "type": "string", "description": "Registered repository name." },
                    "ecosystem": {
                        "type": "string",
                        "enum": ["rust", "npm", "pnpm", "yarn", "bun", "python", "go"],
                        "description": "Optional explicit test runner ecosystem (auto-detected when omitted)."
                    },
                    "filter": { "type": "string", "description": "Optional test name or path filter." },
                    "extra_args": {
                        "type": "array",
                        "items": { "type": "string" },
                        "description": "Optional additional CLI flags passed directly to the test runner."
                    }
                },
                "additionalProperties": false
            }),
            annotations: Some(ToolAnnotations {
                title: Some("Run Tests".to_owned()),
                read_only_hint: Some(false),
                destructive_hint: Some(false),
                idempotent_hint: Some(true),
                open_world_hint: Some(false),
            }),
        }
    }

    fn call(&self, args: Value, ctx: ToolContext) -> BoxFuture<'_, CallToolResult> {
        Box::pin(async move {
            let parsed: RunTestsArgs = match serde_json::from_value(args) {
                Ok(v) => v,
                Err(err) => return CallToolResult::error(format!("invalid arguments: {err}")),
            };

            let (_repo, sandbox) = match self.registry.authorize(&parsed.repo, Capability::RunTests)
            {
                Ok(v) => v,
                Err(err) => return CallToolResult::error(err.to_string()),
            };

            let eco = if let Some(explicit) = parsed.ecosystem {
                explicit
            } else {
                let detected = detect_ecosystems(sandbox.root());
                let Some(first) = detected.into_iter().find(|e| {
                    matches!(
                        e.as_str(),
                        "rust" | "pnpm" | "yarn" | "bun" | "npm" | "python" | "go"
                    )
                }) else {
                    return CallToolResult::error(
                        "could not auto-detect a supported test runner; specify 'ecosystem' or use 'run_command'",
                    );
                };
                first
            };

            let (program, mut cmd_args): (&str, Vec<String>) = match eco.as_str() {
                "rust" => ("cargo", vec!["test".to_owned()]),
                "pnpm" => ("pnpm", vec!["test".to_owned()]),
                "yarn" => ("yarn", vec!["test".to_owned()]),
                "bun" => ("bun", vec!["test".to_owned()]),
                "npm" => ("npm", vec!["test".to_owned(), "--".to_owned()]),
                "python" => ("pytest", Vec::new()),
                "go" => ("go", vec!["test".to_owned(), "./...".to_owned()]),
                other => {
                    return CallToolResult::error(format!("unsupported test ecosystem '{other}'"));
                }
            };

            if let Some(filter) = parsed.filter
                && !filter.trim().is_empty()
            {
                if !is_safe_test_filter(&filter) {
                    return CallToolResult::error(
                        "invalid test filter: leading '-', path traversal ('..'), and control characters are forbidden",
                    );
                }
                match eco.as_str() {
                    "python" => {
                        cmd_args.push("-k".to_owned());
                        cmd_args.push(filter);
                    }
                    "go" => {
                        cmd_args.push("-run".to_owned());
                        cmd_args.push(filter);
                    }
                    _ => cmd_args.push(filter),
                }
            }

            for arg in &parsed.extra_args {
                if !is_safe_test_extra_arg(arg) {
                    return CallToolResult::error(format!(
                        "disallowed run_tests extra_arg '{arg}': only safe test-runner flags and non-traversal identifiers are permitted (use full-tier run_command for custom tooling)"
                    ));
                }
            }
            cmd_args.extend(parsed.extra_args);
            let policy = self.registry.command_policy();

            ctx.emit_progress(
                0.1,
                Some(1.0),
                format!("Running {program} {}…", cmd_args.join(" ")),
            );
            let sub = run_subprocess(
                program,
                &cmd_args,
                sandbox.root(),
                policy.timeout_secs,
                policy.max_output_bytes,
            )
            .await;
            ctx.emit_progress(1.0, Some(1.0), "Test execution finished");

            match sub {
                Ok(output) => CallToolResult::json(&json!({
                    "repo": parsed.repo,
                    "ecosystem": eco,
                    "command": format!("{program} {}", cmd_args.join(" ")),
                    "result": output,
                })),
                Err(err) => CallToolResult::error(err),
            }
        })
    }
}

#[derive(Debug, Deserialize)]
struct RunCommandArgs {
    repo: String,
    program: String,
    #[serde(default)]
    args: Vec<String>,
    #[serde(default)]
    cwd: Option<String>,
}

struct RunCommandTool {
    registry: WorkspaceRegistry,
}

impl ToolHandler for RunCommandTool {
    fn definition(&self) -> ToolDefinition {
        ToolDefinition {
            name: "run_command".to_owned(),
            description: "Execute an allowlisted development executable directly (no shell) inside a repository. Requires 'full' permission tier.".to_owned(),
            input_schema: json!({
                "type": "object",
                "required": ["repo", "program"],
                "properties": {
                    "repo": { "type": "string", "description": "Registered repository name." },
                    "program": { "type": "string", "description": "Allowlisted executable name (e.g. 'cargo', 'npm', 'pytest', 'go', 'ruff')." },
                    "args": {
                        "type": "array",
                        "items": { "type": "string" },
                        "description": "Arguments passed directly to the executable."
                    },
                    "cwd": { "type": "string", "description": "Optional relative working subdirectory inside the repository." }
                },
                "additionalProperties": false
            }),
            annotations: Some(ToolAnnotations {
                title: Some("Run Allowlisted Command".to_owned()),
                read_only_hint: Some(false),
                destructive_hint: Some(true),
                idempotent_hint: Some(false),
                open_world_hint: Some(false),
            }),
        }
    }

    fn preview(&self, args: &Value) -> BoxFuture<'_, Option<String>> {
        let preview = serde_json::from_value::<RunCommandArgs>(args.clone())
            .ok()
            .map(|p| {
                let cwd = p
                    .cwd
                    .filter(|s| !s.trim().is_empty())
                    .map_or_else(String::new, |c| format!(" (cwd: {c})"));
                if p.args.is_empty() {
                    format!("$ {}{cwd}", p.program)
                } else {
                    format!("$ {} {}{cwd}", p.program, p.args.join(" "))
                }
            });
        Box::pin(async move { preview })
    }

    fn call(&self, args: Value, _ctx: ToolContext) -> BoxFuture<'_, CallToolResult> {
        Box::pin(async move {
            let parsed: RunCommandArgs = match serde_json::from_value(args) {
                Ok(v) => v,
                Err(err) => return CallToolResult::error(format!("invalid arguments: {err}")),
            };

            let (_repo, sandbox) = match self
                .registry
                .authorize(&parsed.repo, Capability::RunCommands)
            {
                Ok(v) => v,
                Err(err) => return CallToolResult::error(err.to_string()),
            };

            let policy = self.registry.command_policy();
            let normalized_prog = parsed.program.trim();
            if normalized_prog.contains('/') || normalized_prog.contains('\\') {
                return CallToolResult::error(
                    "program must be a bare executable name (paths are not permitted)",
                );
            }
            let allowed = policy
                .allowed_executables
                .iter()
                .any(|item| item.eq_ignore_ascii_case(normalized_prog));
            if !allowed {
                return CallToolResult::error(format!(
                    "executable '{normalized_prog}' is denied by policy; allowed executables: {}",
                    policy.allowed_executables.join(", ")
                ));
            }

            let work_dir = match parsed.cwd.as_deref() {
                Some(rel) if !rel.trim().is_empty() => match sandbox.resolve_existing(rel) {
                    Ok(p) => p.absolute().to_path_buf(),
                    Err(err) => return CallToolResult::error(err.to_string()),
                },
                _ => sandbox.root().to_path_buf(),
            };

            match run_subprocess(
                normalized_prog,
                &parsed.args,
                &work_dir,
                policy.timeout_secs,
                policy.max_output_bytes,
            )
            .await
            {
                Ok(output) => CallToolResult::json(&json!({
                    "repo": parsed.repo,
                    "program": normalized_prog,
                    "args": parsed.args,
                    "result": output,
                })),
                Err(err) => CallToolResult::error(err),
            }
        })
    }
}

fn is_safe_test_filter(filter: &str) -> bool {
    let trimmed = filter.trim();
    !trimmed.is_empty()
        && trimmed.len() <= 256
        && !trimmed.starts_with('-')
        && !trimmed.contains("..")
        && !trimmed.bytes().any(|b| b.is_ascii_control())
}

fn is_safe_test_extra_arg(arg: &str) -> bool {
    if arg.is_empty() || arg.len() > 128 || arg.bytes().any(|b| b.is_ascii_control()) {
        return false;
    }
    if matches!(
        arg,
        "--" | "--nocapture"
            | "--verbose"
            | "-v"
            | "-vv"
            | "--quiet"
            | "-q"
            | "--workspace"
            | "--all-targets"
            | "--lib"
            | "--bins"
            | "--tests"
            | "--ignored"
            | "--include-ignored"
            | "--test"
            | "-p"
            | "--package"
            | "-race"
            | "-x"
            | "--no-fail-fast"
            | "--show-output"
    ) {
        return true;
    }
    if let Some(val) = arg.strip_prefix("--maxfail=") {
        return !val.is_empty() && val.bytes().all(|b| b.is_ascii_digit());
    }
    if let Some(val) = arg.strip_prefix("-count=") {
        return !val.is_empty() && val.bytes().all(|b| b.is_ascii_digit());
    }
    // Allow plain test/package identifiers (no leading '-', no path traversal, no slashes).
    !arg.starts_with('-')
        && !arg.contains("..")
        && !arg.contains('/')
        && !arg.contains('\\')
        && !arg.contains(':')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn run_tests_blocks_argument_injection_and_path_escapes() {
        assert!(is_safe_test_extra_arg("--nocapture"));
        assert!(is_safe_test_extra_arg("--workspace"));
        assert!(is_safe_test_extra_arg("-race"));
        assert!(is_safe_test_extra_arg("my_unit_test"));

        assert!(!is_safe_test_extra_arg("-exec"));
        assert!(!is_safe_test_extra_arg("--config"));
        assert!(!is_safe_test_extra_arg("--manifest-path"));
        assert!(!is_safe_test_extra_arg("../other-repo/Cargo.toml"));
        assert!(!is_safe_test_extra_arg("../../outside"));
        assert!(!is_safe_test_filter("--exec"));
        assert!(!is_safe_test_filter("../escape"));
    }
}
