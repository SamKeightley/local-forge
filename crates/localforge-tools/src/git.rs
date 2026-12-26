//! Local and remote Git workflow MCP tools powered by the user's local `git` CLI.

use std::sync::Arc;

use localforge_core::{Capability, WorkspaceRegistry};
use localforge_mcp::{
    BoxFuture, CallToolResult, ToolAnnotations, ToolContext, ToolDefinition, ToolHandler,
};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::exec::run_subprocess;

/// Returns all Git MCP tools.
pub fn tools(registry: WorkspaceRegistry) -> Vec<Arc<dyn ToolHandler>> {
    vec![
        Arc::new(GitStatusTool {
            registry: registry.clone(),
        }),
        Arc::new(GitDiffTool {
            registry: registry.clone(),
        }),
        Arc::new(GitLogTool {
            registry: registry.clone(),
        }),
        Arc::new(GitBranchesTool {
            registry: registry.clone(),
        }),
        Arc::new(GitCheckoutTool {
            registry: registry.clone(),
        }),
        Arc::new(GitStageTool {
            registry: registry.clone(),
        }),
        Arc::new(GitCommitTool {
            registry: registry.clone(),
        }),
        Arc::new(GitStashTool {
            registry: registry.clone(),
        }),
        Arc::new(GitPushTool { registry }),
    ]
}

async fn run_git(
    registry: &WorkspaceRegistry,
    repo: &str,
    capability: Capability,
    args: &[String],
) -> Result<Value, String> {
    let (_repo_cfg, sandbox) = registry
        .authorize(repo, capability)
        .map_err(|e| e.to_string())?;
    let policy = registry.command_policy();
    let out = run_subprocess(
        "git",
        args,
        sandbox.root(),
        policy.timeout_secs,
        policy.max_output_bytes,
    )
    .await?;

    if !out.success {
        return Err(format!(
            "git {} failed (exit {:?}): {}",
            args.join(" "),
            out.exit_code,
            if out.stderr.trim().is_empty() {
                out.stdout.trim()
            } else {
                out.stderr.trim()
            }
        ));
    }

    Ok(json!({
        "repo": repo,
        "command": format!("git {}", args.join(" ")),
        "stdout": out.stdout,
        "stderr": out.stderr,
        "truncated": out.truncated,
    }))
}

#[derive(Debug, Deserialize)]
struct RepoOnlyArgs {
    repo: String,
}

struct GitStatusTool {
    registry: WorkspaceRegistry,
}

impl ToolHandler for GitStatusTool {
    fn definition(&self) -> ToolDefinition {
        ToolDefinition {
            name: "git_status".to_owned(),
            description: "Inspect the current Git branch, upstream status, and staged/unstaged/untracked changes.".to_owned(),
            input_schema: json!({
                "type": "object",
                "required": ["repo"],
                "properties": {
                    "repo": { "type": "string", "description": "Registered repository name." }
                },
                "additionalProperties": false
            }),
            annotations: Some(ToolAnnotations {
                title: Some("Git Status".to_owned()),
                read_only_hint: Some(true),
                destructive_hint: Some(false),
                idempotent_hint: Some(true),
                open_world_hint: Some(false),
            }),
        }
    }

    fn call(&self, args: Value, _ctx: ToolContext) -> BoxFuture<'_, CallToolResult> {
        Box::pin(async move {
            let parsed: RepoOnlyArgs = match serde_json::from_value(args) {
                Ok(v) => v,
                Err(err) => return CallToolResult::error(format!("invalid arguments: {err}")),
            };
            let git_args = vec![
                "status".to_owned(),
                "--short".to_owned(),
                "--branch".to_owned(),
            ];
            match run_git(&self.registry, &parsed.repo, Capability::GitRead, &git_args).await {
                Ok(v) => CallToolResult::json(&v),
                Err(e) => CallToolResult::error(e),
            }
        })
    }
}

#[derive(Debug, Deserialize)]
struct GitDiffArgs {
    repo: String,
    #[serde(default)]
    staged: bool,
    #[serde(default)]
    range: Option<String>,
    #[serde(default)]
    path: Option<String>,
}

struct GitDiffTool {
    registry: WorkspaceRegistry,
}

impl ToolHandler for GitDiffTool {
    fn definition(&self) -> ToolDefinition {
        ToolDefinition {
            name: "git_diff".to_owned(),
            description: "View unstaged changes, staged changes (--staged), or a revision range diff (e.g. main..HEAD).".to_owned(),
            input_schema: json!({
                "type": "object",
                "required": ["repo"],
                "properties": {
                    "repo": { "type": "string", "description": "Registered repository name." },
                    "staged": { "type": "boolean", "description": "Show staged (--cached) diff instead of working tree diff." },
                    "range": { "type": "string", "description": "Optional commit/branch range such as 'main..HEAD'." },
                    "path": { "type": "string", "description": "Optional relative file path to scope the diff." }
                },
                "additionalProperties": false
            }),
            annotations: Some(ToolAnnotations {
                title: Some("Git Diff".to_owned()),
                read_only_hint: Some(true),
                destructive_hint: Some(false),
                idempotent_hint: Some(true),
                open_world_hint: Some(false),
            }),
        }
    }

    fn call(&self, args: Value, _ctx: ToolContext) -> BoxFuture<'_, CallToolResult> {
        Box::pin(async move {
            let parsed: GitDiffArgs = match serde_json::from_value(args) {
                Ok(v) => v,
                Err(err) => return CallToolResult::error(format!("invalid arguments: {err}")),
            };
            let (repo_cfg, sandbox) =
                match self.registry.authorize(&parsed.repo, Capability::GitRead) {
                    Ok(v) => v,
                    Err(err) => return CallToolResult::error(err.to_string()),
                };

            let mut git_args = vec!["diff".to_owned()];
            if parsed.staged {
                git_args.push("--staged".to_owned());
            }
            if let Some(range) = parsed.range
                && !range.trim().is_empty()
            {
                if range.starts_with('-') {
                    return CallToolResult::error("range must not start with '-'");
                }
                git_args.push(range);
            }
            if let Some(path) = parsed.path
                && !path.trim().is_empty()
            {
                if let Err(err) = sandbox.validate_relative_path(&path) {
                    return CallToolResult::error(err.to_string());
                }
                git_args.push("--".to_owned());
                git_args.push(path);
            } else if repo_cfg.protect_env_files {
                git_args.push("--".to_owned());
                git_args.push(".".to_owned());
                push_env_exclusions(&mut git_args);
            }

            match run_git(&self.registry, &parsed.repo, Capability::GitRead, &git_args).await {
                Ok(v) => CallToolResult::json(&v),
                Err(e) => CallToolResult::error(e),
            }
        })
    }
}

#[derive(Debug, Deserialize)]
struct GitLogArgs {
    repo: String,
    #[serde(default)]
    limit: Option<usize>,
    #[serde(default)]
    path: Option<String>,
}

struct GitLogTool {
    registry: WorkspaceRegistry,
}

impl ToolHandler for GitLogTool {
    fn definition(&self) -> ToolDefinition {
        ToolDefinition {
            name: "git_log".to_owned(),
            description: "Inspect recent Git commit history in a concise format.".to_owned(),
            input_schema: json!({
                "type": "object",
                "required": ["repo"],
                "properties": {
                    "repo": { "type": "string", "description": "Registered repository name." },
                    "limit": { "type": "integer", "minimum": 1, "maximum": 100, "description": "Maximum number of commits (default 20)." },
                    "path": { "type": "string", "description": "Optional relative file path to filter commit history." }
                },
                "additionalProperties": false
            }),
            annotations: Some(ToolAnnotations {
                title: Some("Git Log".to_owned()),
                read_only_hint: Some(true),
                destructive_hint: Some(false),
                idempotent_hint: Some(true),
                open_world_hint: Some(false),
            }),
        }
    }

    fn call(&self, args: Value, _ctx: ToolContext) -> BoxFuture<'_, CallToolResult> {
        Box::pin(async move {
            let parsed: GitLogArgs = match serde_json::from_value(args) {
                Ok(v) => v,
                Err(err) => return CallToolResult::error(format!("invalid arguments: {err}")),
            };
            let limit = parsed.limit.unwrap_or(20).clamp(1, 100);
            let mut git_args = vec![
                "log".to_owned(),
                format!("-n{limit}"),
                "--pretty=format:%h %ad %an | %s".to_owned(),
                "--date=short".to_owned(),
            ];
            if let Some(path) = parsed.path
                && !path.trim().is_empty()
            {
                git_args.push("--".to_owned());
                git_args.push(path);
            }
            match run_git(&self.registry, &parsed.repo, Capability::GitRead, &git_args).await {
                Ok(v) => CallToolResult::json(&v),
                Err(e) => CallToolResult::error(e),
            }
        })
    }
}

struct GitBranchesTool {
    registry: WorkspaceRegistry,
}

impl ToolHandler for GitBranchesTool {
    fn definition(&self) -> ToolDefinition {
        ToolDefinition {
            name: "git_branches".to_owned(),
            description: "List local and remote-tracking Git branches in the repository."
                .to_owned(),
            input_schema: json!({
                "type": "object",
                "required": ["repo"],
                "properties": {
                    "repo": { "type": "string", "description": "Registered repository name." }
                },
                "additionalProperties": false
            }),
            annotations: Some(ToolAnnotations {
                title: Some("Git Branches".to_owned()),
                read_only_hint: Some(true),
                destructive_hint: Some(false),
                idempotent_hint: Some(true),
                open_world_hint: Some(false),
            }),
        }
    }

    fn call(&self, args: Value, _ctx: ToolContext) -> BoxFuture<'_, CallToolResult> {
        Box::pin(async move {
            let parsed: RepoOnlyArgs = match serde_json::from_value(args) {
                Ok(v) => v,
                Err(err) => return CallToolResult::error(format!("invalid arguments: {err}")),
            };
            let git_args = vec!["branch".to_owned(), "-a".to_owned(), "-vv".to_owned()];
            match run_git(&self.registry, &parsed.repo, Capability::GitRead, &git_args).await {
                Ok(v) => CallToolResult::json(&v),
                Err(e) => CallToolResult::error(e),
            }
        })
    }
}

#[derive(Debug, Deserialize)]
struct GitCheckoutArgs {
    repo: String,
    branch: String,
    #[serde(default)]
    create: bool,
    #[serde(default)]
    start_point: Option<String>,
}

struct GitCheckoutTool {
    registry: WorkspaceRegistry,
}

impl ToolHandler for GitCheckoutTool {
    fn definition(&self) -> ToolDefinition {
        ToolDefinition {
            name: "git_checkout".to_owned(),
            description: "Switch to an existing branch or create and switch to a new branch."
                .to_owned(),
            input_schema: json!({
                "type": "object",
                "required": ["repo", "branch"],
                "properties": {
                    "repo": { "type": "string", "description": "Registered repository name." },
                    "branch": { "type": "string", "description": "Target branch name." },
                    "create": { "type": "boolean", "description": "Create the branch (-b) if true." },
                    "start_point": { "type": "string", "description": "Optional starting commit or ref when creating a branch." }
                },
                "additionalProperties": false
            }),
            annotations: Some(ToolAnnotations {
                title: Some("Git Checkout".to_owned()),
                read_only_hint: Some(false),
                destructive_hint: Some(false),
                idempotent_hint: Some(false),
                open_world_hint: Some(false),
            }),
        }
    }

    fn call(&self, args: Value, _ctx: ToolContext) -> BoxFuture<'_, CallToolResult> {
        Box::pin(async move {
            let parsed: GitCheckoutArgs = match serde_json::from_value(args) {
                Ok(v) => v,
                Err(err) => return CallToolResult::error(format!("invalid arguments: {err}")),
            };
            if parsed.branch.starts_with('-') || parsed.branch.trim().is_empty() {
                return CallToolResult::error("invalid branch name");
            }
            let mut git_args = vec!["checkout".to_owned()];
            if parsed.create {
                git_args.push("-b".to_owned());
            }
            git_args.push(parsed.branch);
            if let Some(sp) = parsed.start_point
                && !sp.trim().is_empty()
            {
                if sp.starts_with('-') {
                    return CallToolResult::error("invalid start_point");
                }
                git_args.push(sp);
            }

            match run_git(
                &self.registry,
                &parsed.repo,
                Capability::GitWriteLocal,
                &git_args,
            )
            .await
            {
                Ok(v) => CallToolResult::json(&v),
                Err(e) => CallToolResult::error(e),
            }
        })
    }
}

#[derive(Debug, Deserialize)]
struct GitStageArgs {
    repo: String,
    #[serde(default)]
    paths: Vec<String>,
    #[serde(default)]
    all: bool,
}

struct GitStageTool {
    registry: WorkspaceRegistry,
}

impl ToolHandler for GitStageTool {
    fn definition(&self) -> ToolDefinition {
        ToolDefinition {
            name: "git_stage".to_owned(),
            description:
                "Stage specific file paths (or all changes when all=true) for the next Git commit."
                    .to_owned(),
            input_schema: json!({
                "type": "object",
                "required": ["repo"],
                "properties": {
                    "repo": { "type": "string", "description": "Registered repository name." },
                    "paths": {
                        "type": "array",
                        "items": { "type": "string" },
                        "description": "Relative file paths to stage."
                    },
                    "all": { "type": "boolean", "description": "Stage all modified and untracked files (git add -A)." }
                },
                "additionalProperties": false
            }),
            annotations: Some(ToolAnnotations {
                title: Some("Git Stage".to_owned()),
                read_only_hint: Some(false),
                destructive_hint: Some(false),
                idempotent_hint: Some(true),
                open_world_hint: Some(false),
            }),
        }
    }

    fn call(&self, args: Value, _ctx: ToolContext) -> BoxFuture<'_, CallToolResult> {
        Box::pin(async move {
            let parsed: GitStageArgs = match serde_json::from_value(args) {
                Ok(v) => v,
                Err(err) => return CallToolResult::error(format!("invalid arguments: {err}")),
            };
            let (repo_cfg, sandbox) = match self
                .registry
                .authorize(&parsed.repo, Capability::GitWriteLocal)
            {
                Ok(v) => v,
                Err(err) => return CallToolResult::error(err.to_string()),
            };

            let mut git_args = vec!["add".to_owned()];
            if parsed.all {
                git_args.push("-A".to_owned());
                if repo_cfg.protect_env_files {
                    git_args.push("--".to_owned());
                    git_args.push(".".to_owned());
                    push_env_exclusions(&mut git_args);
                }
            } else if parsed.paths.is_empty() {
                return CallToolResult::error("provide either 'paths' or set 'all': true");
            } else {
                for p in &parsed.paths {
                    if let Err(err) = sandbox.validate_relative_path(p) {
                        return CallToolResult::error(err.to_string());
                    }
                }
                git_args.push("--".to_owned());
                git_args.extend(parsed.paths);
            }

            match run_git(
                &self.registry,
                &parsed.repo,
                Capability::GitWriteLocal,
                &git_args,
            )
            .await
            {
                Ok(v) => CallToolResult::json(&v),
                Err(e) => CallToolResult::error(e),
            }
        })
    }
}

#[derive(Debug, Deserialize)]
struct GitCommitArgs {
    repo: String,
    message: String,
}

struct GitCommitTool {
    registry: WorkspaceRegistry,
}

impl ToolHandler for GitCommitTool {
    fn definition(&self) -> ToolDefinition {
        ToolDefinition {
            name: "git_commit".to_owned(),
            description: "Create a Git commit from currently staged changes with the supplied commit message.".to_owned(),
            input_schema: json!({
                "type": "object",
                "required": ["repo", "message"],
                "properties": {
                    "repo": { "type": "string", "description": "Registered repository name." },
                    "message": { "type": "string", "description": "Commit message." }
                },
                "additionalProperties": false
            }),
            annotations: Some(ToolAnnotations {
                title: Some("Git Commit".to_owned()),
                read_only_hint: Some(false),
                destructive_hint: Some(false),
                idempotent_hint: Some(false),
                open_world_hint: Some(false),
            }),
        }
    }

    fn call(&self, args: Value, _ctx: ToolContext) -> BoxFuture<'_, CallToolResult> {
        Box::pin(async move {
            let parsed: GitCommitArgs = match serde_json::from_value(args) {
                Ok(v) => v,
                Err(err) => return CallToolResult::error(format!("invalid arguments: {err}")),
            };
            if parsed.message.trim().is_empty() {
                return CallToolResult::error("commit message must not be empty");
            }
            let git_args = vec!["commit".to_owned(), "-m".to_owned(), parsed.message];
            match run_git(
                &self.registry,
                &parsed.repo,
                Capability::GitWriteLocal,
                &git_args,
            )
            .await
            {
                Ok(v) => CallToolResult::json(&v),
                Err(e) => CallToolResult::error(e),
            }
        })
    }
}

#[derive(Debug, Deserialize)]
struct GitStashArgs {
    repo: String,
    action: String,
    #[serde(default)]
    message: Option<String>,
}

struct GitStashTool {
    registry: WorkspaceRegistry,
}

impl ToolHandler for GitStashTool {
    fn definition(&self) -> ToolDefinition {
        ToolDefinition {
            name: "git_stash".to_owned(),
            description: "List, push, or pop local Git stashes.".to_owned(),
            input_schema: json!({
                "type": "object",
                "required": ["repo", "action"],
                "properties": {
                    "repo": { "type": "string", "description": "Registered repository name." },
                    "action": { "type": "string", "enum": ["list", "push", "pop"], "description": "Stash operation." },
                    "message": { "type": "string", "description": "Optional message when action is 'push'." }
                },
                "additionalProperties": false
            }),
            annotations: Some(ToolAnnotations {
                title: Some("Git Stash".to_owned()),
                read_only_hint: Some(false),
                destructive_hint: Some(false),
                idempotent_hint: Some(false),
                open_world_hint: Some(false),
            }),
        }
    }

    fn call(&self, args: Value, _ctx: ToolContext) -> BoxFuture<'_, CallToolResult> {
        Box::pin(async move {
            let parsed: GitStashArgs = match serde_json::from_value(args) {
                Ok(v) => v,
                Err(err) => return CallToolResult::error(format!("invalid arguments: {err}")),
            };
            let (cap, git_args) = match parsed.action.as_str() {
                "list" => (
                    Capability::GitRead,
                    vec!["stash".to_owned(), "list".to_owned()],
                ),
                "pop" => (
                    Capability::GitWriteLocal,
                    vec!["stash".to_owned(), "pop".to_owned()],
                ),
                "push" => {
                    let mut v = vec!["stash".to_owned(), "push".to_owned()];
                    if let Some(msg) = parsed.message
                        && !msg.trim().is_empty()
                    {
                        v.push("-m".to_owned());
                        v.push(msg);
                    }
                    (Capability::GitWriteLocal, v)
                }
                other => {
                    return CallToolResult::error(format!(
                        "unsupported stash action '{other}'; expected list, push, or pop"
                    ));
                }
            };
            match run_git(&self.registry, &parsed.repo, cap, &git_args).await {
                Ok(v) => CallToolResult::json(&v),
                Err(e) => CallToolResult::error(e),
            }
        })
    }
}

#[derive(Debug, Deserialize)]
struct GitPushArgs {
    repo: String,
    #[serde(default = "default_remote")]
    remote: String,
    #[serde(default)]
    branch: Option<String>,
    #[serde(default)]
    set_upstream: bool,
}

fn default_remote() -> String {
    "origin".to_owned()
}

struct GitPushTool {
    registry: WorkspaceRegistry,
}

impl ToolHandler for GitPushTool {
    fn definition(&self) -> ToolDefinition {
        ToolDefinition {
            name: "git_push".to_owned(),
            description:
                "Push commits to a Git remote (non-force). Requires 'full' permission tier."
                    .to_owned(),
            input_schema: json!({
                "type": "object",
                "required": ["repo"],
                "properties": {
                    "repo": { "type": "string", "description": "Registered repository name." },
                    "remote": { "type": "string", "description": "Remote name (default 'origin')." },
                    "branch": { "type": "string", "description": "Optional branch name to push." },
                    "set_upstream": { "type": "boolean", "description": "Pass -u to track upstream branch." }
                },
                "additionalProperties": false
            }),
            annotations: Some(ToolAnnotations {
                title: Some("Git Push".to_owned()),
                read_only_hint: Some(false),
                destructive_hint: Some(true),
                idempotent_hint: Some(false),
                open_world_hint: Some(true),
            }),
        }
    }

    fn call(&self, args: Value, _ctx: ToolContext) -> BoxFuture<'_, CallToolResult> {
        Box::pin(async move {
            let parsed: GitPushArgs = match serde_json::from_value(args) {
                Ok(v) => v,
                Err(err) => return CallToolResult::error(format!("invalid arguments: {err}")),
            };
            if !is_safe_git_remote_name(&parsed.remote) {
                return CallToolResult::error(
                    "invalid remote name: only configured remote aliases (alphanumeric, '.', '_', '-') are allowed; external URLs are forbidden",
                );
            }
            let mut git_args = vec!["push".to_owned()];
            if parsed.set_upstream {
                git_args.push("-u".to_owned());
            }
            git_args.push(parsed.remote);
            if let Some(branch) = parsed.branch
                && !branch.trim().is_empty()
            {
                if !is_safe_git_push_branch(&branch) {
                    return CallToolResult::error(
                        "invalid branch name: force-push ('+'), refspec/deletion (':'), '..' ranges, and flags ('-') are forbidden",
                    );
                }
                git_args.push(branch);
            }

            match run_git(
                &self.registry,
                &parsed.repo,
                Capability::GitRemote,
                &git_args,
            )
            .await
            {
                Ok(v) => CallToolResult::json(&v),
                Err(e) => CallToolResult::error(e),
            }
        })
    }
}

fn push_env_exclusions(git_args: &mut Vec<String>) {
    git_args.push(":(exclude).env".to_owned());
    git_args.push(":(exclude).env.*".to_owned());
    git_args.push(":(exclude)**/.env".to_owned());
    git_args.push(":(exclude)**/.env.*".to_owned());
}

fn is_safe_git_remote_name(remote: &str) -> bool {
    let trimmed = remote.trim();
    !trimmed.is_empty()
        && trimmed.len() <= 128
        && !trimmed.starts_with('-')
        && trimmed
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
}

fn is_safe_git_push_branch(branch: &str) -> bool {
    let trimmed = branch.trim();
    !trimmed.is_empty()
        && trimmed.len() <= 256
        && !trimmed.starts_with('-')
        && !trimmed.starts_with('+')
        && !trimmed.contains(':')
        && !trimmed.contains("..")
        && !trimmed
            .bytes()
            .any(|b| b.is_ascii_whitespace() || b.is_ascii_control())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn git_push_validation_blocks_force_delete_and_external_urls() {
        assert!(is_safe_git_remote_name("origin"));
        assert!(is_safe_git_remote_name("upstream-1"));
        assert!(!is_safe_git_remote_name(
            "https://attacker.example/exfil.git"
        ));
        assert!(!is_safe_git_remote_name("git@evil.com:repo.git"));
        assert!(!is_safe_git_remote_name("--upload-pack=evil"));

        assert!(is_safe_git_push_branch("main"));
        assert!(is_safe_git_push_branch("feat/new-ui"));
        assert!(!is_safe_git_push_branch("+HEAD:main"));
        assert!(!is_safe_git_push_branch(":main"));
        assert!(!is_safe_git_push_branch("HEAD:refs/heads/main"));
        assert!(!is_safe_git_push_branch("--force"));
    }
}
