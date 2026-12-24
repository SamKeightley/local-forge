//! GitHub Pull Request, Issue, and Actions workflow tools powered by the local `gh` CLI.

use std::sync::Arc;

use localforge_core::{Capability, WorkspaceRegistry};
use localforge_mcp::{
    BoxFuture, CallToolResult, ToolAnnotations, ToolContext, ToolDefinition, ToolHandler,
};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::exec::run_subprocess;

/// Returns all GitHub (`gh`) MCP tools.
pub fn tools(registry: WorkspaceRegistry) -> Vec<Arc<dyn ToolHandler>> {
    vec![
        Arc::new(GhPrListTool {
            registry: registry.clone(),
        }),
        Arc::new(GhPrViewTool {
            registry: registry.clone(),
        }),
        Arc::new(GhPrChecksTool {
            registry: registry.clone(),
        }),
        Arc::new(GhPrCreateTool {
            registry: registry.clone(),
        }),
        Arc::new(GhIssueListTool {
            registry: registry.clone(),
        }),
        Arc::new(GhIssueViewTool {
            registry: registry.clone(),
        }),
        Arc::new(GhIssueCreateTool {
            registry: registry.clone(),
        }),
        Arc::new(GhRunListTool {
            registry: registry.clone(),
        }),
        Arc::new(GhRunViewTool { registry }),
    ]
}

async fn run_gh(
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
        "gh",
        args,
        sandbox.root(),
        policy.timeout_secs,
        policy.max_output_bytes,
    )
    .await?;

    if !out.success {
        return Err(format!(
            "gh {} failed (exit {:?}): {}",
            args.join(" "),
            out.exit_code,
            if out.stderr.trim().is_empty() {
                out.stdout.trim()
            } else {
                out.stderr.trim()
            }
        ));
    }

    // Parse JSON output automatically when `gh --json` is used.
    if let Ok(parsed_json) = serde_json::from_str::<Value>(out.stdout.trim()) {
        return Ok(json!({
            "repo": repo,
            "data": parsed_json,
        }));
    }

    Ok(json!({
        "repo": repo,
        "stdout": out.stdout,
        "stderr": out.stderr,
        "truncated": out.truncated,
    }))
}

#[derive(Debug, Deserialize)]
struct GhPrListArgs {
    repo: String,
    #[serde(default)]
    state: Option<String>,
    #[serde(default)]
    limit: Option<usize>,
}

struct GhPrListTool {
    registry: WorkspaceRegistry,
}

impl ToolHandler for GhPrListTool {
    fn definition(&self) -> ToolDefinition {
        ToolDefinition {
            name: "gh_pr_list".to_owned(),
            description:
                "List GitHub pull requests for a repository using the authenticated local `gh` CLI."
                    .to_owned(),
            input_schema: json!({
                "type": "object",
                "required": ["repo"],
                "properties": {
                    "repo": { "type": "string", "description": "Registered repository name." },
                    "state": { "type": "string", "enum": ["open", "closed", "merged", "all"], "description": "Filter PR state (default 'open')." },
                    "limit": { "type": "integer", "minimum": 1, "maximum": 100, "description": "Maximum PRs to return (default 20)." }
                },
                "additionalProperties": false
            }),
            annotations: Some(ToolAnnotations {
                title: Some("GitHub List PRs".to_owned()),
                read_only_hint: Some(true),
                destructive_hint: Some(false),
                idempotent_hint: Some(true),
                open_world_hint: Some(true),
            }),
        }
    }

    fn call(&self, args: Value, _ctx: ToolContext) -> BoxFuture<'_, CallToolResult> {
        Box::pin(async move {
            let parsed: GhPrListArgs = match serde_json::from_value(args) {
                Ok(v) => v,
                Err(err) => return CallToolResult::error(format!("invalid arguments: {err}")),
            };
            let state = parsed.state.unwrap_or_else(|| "open".to_owned());
            let limit = parsed.limit.unwrap_or(20).clamp(1, 100);
            let gh_args = vec![
                "pr".to_owned(),
                "list".to_owned(),
                "--state".to_owned(),
                state,
                "--limit".to_owned(),
                limit.to_string(),
                "--json".to_owned(),
                "number,title,state,author,headRefName,baseRefName,isDraft,updatedAt,url"
                    .to_owned(),
            ];
            match run_gh(
                &self.registry,
                &parsed.repo,
                Capability::GitHubRead,
                &gh_args,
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
struct GhPrViewArgs {
    repo: String,
    number: u64,
}

struct GhPrViewTool {
    registry: WorkspaceRegistry,
}

impl ToolHandler for GhPrViewTool {
    fn definition(&self) -> ToolDefinition {
        ToolDefinition {
            name: "gh_pr_view".to_owned(),
            description: "Inspect detailed metadata, description, reviews, and comments for a specific GitHub pull request.".to_owned(),
            input_schema: json!({
                "type": "object",
                "required": ["repo", "number"],
                "properties": {
                    "repo": { "type": "string", "description": "Registered repository name." },
                    "number": { "type": "integer", "minimum": 1, "description": "Pull request number." }
                },
                "additionalProperties": false
            }),
            annotations: Some(ToolAnnotations {
                title: Some("GitHub View PR".to_owned()),
                read_only_hint: Some(true),
                destructive_hint: Some(false),
                idempotent_hint: Some(true),
                open_world_hint: Some(true),
            }),
        }
    }

    fn call(&self, args: Value, _ctx: ToolContext) -> BoxFuture<'_, CallToolResult> {
        Box::pin(async move {
            let parsed: GhPrViewArgs = match serde_json::from_value(args) {
                Ok(v) => v,
                Err(err) => return CallToolResult::error(format!("invalid arguments: {err}")),
            };
            let gh_args = vec![
                "pr".to_owned(),
                "view".to_owned(),
                parsed.number.to_string(),
                "--json".to_owned(),
                "number,title,body,state,author,headRefName,baseRefName,mergeable,reviewDecision,comments,files,url".to_owned(),
            ];
            match run_gh(
                &self.registry,
                &parsed.repo,
                Capability::GitHubRead,
                &gh_args,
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
struct GhPrChecksArgs {
    repo: String,
    #[serde(default)]
    number: Option<u64>,
}

struct GhPrChecksTool {
    registry: WorkspaceRegistry,
}

impl ToolHandler for GhPrChecksTool {
    fn definition(&self) -> ToolDefinition {
        ToolDefinition {
            name: "gh_pr_checks".to_owned(),
            description:
                "View CI status checks for a specific pull request or the current branch's PR."
                    .to_owned(),
            input_schema: json!({
                "type": "object",
                "required": ["repo"],
                "properties": {
                    "repo": { "type": "string", "description": "Registered repository name." },
                    "number": { "type": "integer", "minimum": 1, "description": "Optional PR number (defaults to current branch)." }
                },
                "additionalProperties": false
            }),
            annotations: Some(ToolAnnotations {
                title: Some("GitHub PR Checks".to_owned()),
                read_only_hint: Some(true),
                destructive_hint: Some(false),
                idempotent_hint: Some(true),
                open_world_hint: Some(true),
            }),
        }
    }

    fn call(&self, args: Value, _ctx: ToolContext) -> BoxFuture<'_, CallToolResult> {
        Box::pin(async move {
            let parsed: GhPrChecksArgs = match serde_json::from_value(args) {
                Ok(v) => v,
                Err(err) => return CallToolResult::error(format!("invalid arguments: {err}")),
            };
            let mut gh_args = vec!["pr".to_owned(), "checks".to_owned()];
            if let Some(num) = parsed.number {
                gh_args.push(num.to_string());
            }
            match run_gh(
                &self.registry,
                &parsed.repo,
                Capability::GitHubRead,
                &gh_args,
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
struct GhPrCreateArgs {
    repo: String,
    title: String,
    body: String,
    #[serde(default)]
    base: Option<String>,
    #[serde(default)]
    head: Option<String>,
    #[serde(default)]
    draft: bool,
}

struct GhPrCreateTool {
    registry: WorkspaceRegistry,
}

impl ToolHandler for GhPrCreateTool {
    fn definition(&self) -> ToolDefinition {
        ToolDefinition {
            name: "gh_pr_create".to_owned(),
            description: "Create a new GitHub pull request from the current or specified branch. Requires 'full' permission tier.".to_owned(),
            input_schema: json!({
                "type": "object",
                "required": ["repo", "title", "body"],
                "properties": {
                    "repo": { "type": "string", "description": "Registered repository name." },
                    "title": { "type": "string", "description": "Pull request title." },
                    "body": { "type": "string", "description": "Pull request Markdown body." },
                    "base": { "type": "string", "description": "Optional base branch (e.g. 'main')." },
                    "head": { "type": "string", "description": "Optional head branch." },
                    "draft": { "type": "boolean", "description": "Create as a draft pull request." }
                },
                "additionalProperties": false
            }),
            annotations: Some(ToolAnnotations {
                title: Some("GitHub Create PR".to_owned()),
                read_only_hint: Some(false),
                destructive_hint: Some(false),
                idempotent_hint: Some(false),
                open_world_hint: Some(true),
            }),
        }
    }

    fn call(&self, args: Value, _ctx: ToolContext) -> BoxFuture<'_, CallToolResult> {
        Box::pin(async move {
            let parsed: GhPrCreateArgs = match serde_json::from_value(args) {
                Ok(v) => v,
                Err(err) => return CallToolResult::error(format!("invalid arguments: {err}")),
            };
            let mut gh_args = vec![
                "pr".to_owned(),
                "create".to_owned(),
                "--title".to_owned(),
                parsed.title,
                "--body".to_owned(),
                parsed.body,
            ];
            if let Some(base) = parsed.base
                && !base.trim().is_empty()
            {
                gh_args.push("--base".to_owned());
                gh_args.push(base);
            }
            if let Some(head) = parsed.head
                && !head.trim().is_empty()
            {
                gh_args.push("--head".to_owned());
                gh_args.push(head);
            }
            if parsed.draft {
                gh_args.push("--draft".to_owned());
            }
            match run_gh(
                &self.registry,
                &parsed.repo,
                Capability::GitHubWrite,
                &gh_args,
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
struct GhIssueListArgs {
    repo: String,
    #[serde(default)]
    state: Option<String>,
    #[serde(default)]
    limit: Option<usize>,
}

struct GhIssueListTool {
    registry: WorkspaceRegistry,
}

impl ToolHandler for GhIssueListTool {
    fn definition(&self) -> ToolDefinition {
        ToolDefinition {
            name: "gh_issue_list".to_owned(),
            description: "List GitHub issues for a repository.".to_owned(),
            input_schema: json!({
                "type": "object",
                "required": ["repo"],
                "properties": {
                    "repo": { "type": "string", "description": "Registered repository name." },
                    "state": { "type": "string", "enum": ["open", "closed", "all"], "description": "Issue state filter (default 'open')." },
                    "limit": { "type": "integer", "minimum": 1, "maximum": 100, "description": "Maximum issues to return (default 20)." }
                },
                "additionalProperties": false
            }),
            annotations: Some(ToolAnnotations {
                title: Some("GitHub List Issues".to_owned()),
                read_only_hint: Some(true),
                destructive_hint: Some(false),
                idempotent_hint: Some(true),
                open_world_hint: Some(true),
            }),
        }
    }

    fn call(&self, args: Value, _ctx: ToolContext) -> BoxFuture<'_, CallToolResult> {
        Box::pin(async move {
            let parsed: GhIssueListArgs = match serde_json::from_value(args) {
                Ok(v) => v,
                Err(err) => return CallToolResult::error(format!("invalid arguments: {err}")),
            };
            let state = parsed.state.unwrap_or_else(|| "open".to_owned());
            let limit = parsed.limit.unwrap_or(20).clamp(1, 100);
            let gh_args = vec![
                "issue".to_owned(),
                "list".to_owned(),
                "--state".to_owned(),
                state,
                "--limit".to_owned(),
                limit.to_string(),
                "--json".to_owned(),
                "number,title,state,author,labels,updatedAt,url".to_owned(),
            ];
            match run_gh(
                &self.registry,
                &parsed.repo,
                Capability::GitHubRead,
                &gh_args,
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
struct GhIssueViewArgs {
    repo: String,
    number: u64,
}

struct GhIssueViewTool {
    registry: WorkspaceRegistry,
}

impl ToolHandler for GhIssueViewTool {
    fn definition(&self) -> ToolDefinition {
        ToolDefinition {
            name: "gh_issue_view".to_owned(),
            description: "View full details and comments for a specific GitHub issue.".to_owned(),
            input_schema: json!({
                "type": "object",
                "required": ["repo", "number"],
                "properties": {
                    "repo": { "type": "string", "description": "Registered repository name." },
                    "number": { "type": "integer", "minimum": 1, "description": "Issue number." }
                },
                "additionalProperties": false
            }),
            annotations: Some(ToolAnnotations {
                title: Some("GitHub View Issue".to_owned()),
                read_only_hint: Some(true),
                destructive_hint: Some(false),
                idempotent_hint: Some(true),
                open_world_hint: Some(true),
            }),
        }
    }

    fn call(&self, args: Value, _ctx: ToolContext) -> BoxFuture<'_, CallToolResult> {
        Box::pin(async move {
            let parsed: GhIssueViewArgs = match serde_json::from_value(args) {
                Ok(v) => v,
                Err(err) => return CallToolResult::error(format!("invalid arguments: {err}")),
            };
            let gh_args = vec![
                "issue".to_owned(),
                "view".to_owned(),
                parsed.number.to_string(),
                "--json".to_owned(),
                "number,title,body,state,author,labels,comments,url".to_owned(),
            ];
            match run_gh(
                &self.registry,
                &parsed.repo,
                Capability::GitHubRead,
                &gh_args,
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
struct GhIssueCreateArgs {
    repo: String,
    title: String,
    body: String,
    #[serde(default)]
    labels: Vec<String>,
}

struct GhIssueCreateTool {
    registry: WorkspaceRegistry,
}

impl ToolHandler for GhIssueCreateTool {
    fn definition(&self) -> ToolDefinition {
        ToolDefinition {
            name: "gh_issue_create".to_owned(),
            description:
                "Create a new GitHub issue in the repository. Requires 'full' permission tier."
                    .to_owned(),
            input_schema: json!({
                "type": "object",
                "required": ["repo", "title", "body"],
                "properties": {
                    "repo": { "type": "string", "description": "Registered repository name." },
                    "title": { "type": "string", "description": "Issue title." },
                    "body": { "type": "string", "description": "Issue Markdown body." },
                    "labels": {
                        "type": "array",
                        "items": { "type": "string" },
                        "description": "Optional labels to apply."
                    }
                },
                "additionalProperties": false
            }),
            annotations: Some(ToolAnnotations {
                title: Some("GitHub Create Issue".to_owned()),
                read_only_hint: Some(false),
                destructive_hint: Some(false),
                idempotent_hint: Some(false),
                open_world_hint: Some(true),
            }),
        }
    }

    fn call(&self, args: Value, _ctx: ToolContext) -> BoxFuture<'_, CallToolResult> {
        Box::pin(async move {
            let parsed: GhIssueCreateArgs = match serde_json::from_value(args) {
                Ok(v) => v,
                Err(err) => return CallToolResult::error(format!("invalid arguments: {err}")),
            };
            let mut gh_args = vec![
                "issue".to_owned(),
                "create".to_owned(),
                "--title".to_owned(),
                parsed.title,
                "--body".to_owned(),
                parsed.body,
            ];
            for label in parsed.labels {
                if !label.trim().is_empty() {
                    gh_args.push("--label".to_owned());
                    gh_args.push(label);
                }
            }
            match run_gh(
                &self.registry,
                &parsed.repo,
                Capability::GitHubWrite,
                &gh_args,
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
struct GhRunListArgs {
    repo: String,
    #[serde(default)]
    limit: Option<usize>,
}

struct GhRunListTool {
    registry: WorkspaceRegistry,
}

impl ToolHandler for GhRunListTool {
    fn definition(&self) -> ToolDefinition {
        ToolDefinition {
            name: "gh_run_list".to_owned(),
            description: "List recent GitHub Actions workflow runs for a repository.".to_owned(),
            input_schema: json!({
                "type": "object",
                "required": ["repo"],
                "properties": {
                    "repo": { "type": "string", "description": "Registered repository name." },
                    "limit": { "type": "integer", "minimum": 1, "maximum": 50, "description": "Maximum workflow runs to return (default 15)." }
                },
                "additionalProperties": false
            }),
            annotations: Some(ToolAnnotations {
                title: Some("GitHub Actions Runs".to_owned()),
                read_only_hint: Some(true),
                destructive_hint: Some(false),
                idempotent_hint: Some(true),
                open_world_hint: Some(true),
            }),
        }
    }

    fn call(&self, args: Value, _ctx: ToolContext) -> BoxFuture<'_, CallToolResult> {
        Box::pin(async move {
            let parsed: GhRunListArgs = match serde_json::from_value(args) {
                Ok(v) => v,
                Err(err) => return CallToolResult::error(format!("invalid arguments: {err}")),
            };
            let limit = parsed.limit.unwrap_or(15).clamp(1, 50);
            let gh_args = vec![
                "run".to_owned(),
                "list".to_owned(),
                "--limit".to_owned(),
                limit.to_string(),
                "--json".to_owned(),
                "databaseId,displayTitle,workflowName,status,conclusion,headBranch,createdAt,url"
                    .to_owned(),
            ];
            match run_gh(
                &self.registry,
                &parsed.repo,
                Capability::GitHubRead,
                &gh_args,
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
struct GhRunViewArgs {
    repo: String,
    run_id: u64,
    #[serde(default)]
    log_failed: bool,
}

struct GhRunViewTool {
    registry: WorkspaceRegistry,
}

impl ToolHandler for GhRunViewTool {
    fn definition(&self) -> ToolDefinition {
        ToolDefinition {
            name: "gh_run_view".to_owned(),
            description:
                "Inspect a GitHub Actions workflow run or retrieve logs from its failed steps."
                    .to_owned(),
            input_schema: json!({
                "type": "object",
                "required": ["repo", "run_id"],
                "properties": {
                    "repo": { "type": "string", "description": "Registered repository name." },
                    "run_id": { "type": "integer", "minimum": 1, "description": "GitHub Actions run databaseId." },
                    "log_failed": { "type": "boolean", "description": "Fetch failed job logs instead of summary JSON." }
                },
                "additionalProperties": false
            }),
            annotations: Some(ToolAnnotations {
                title: Some("GitHub View Workflow Run".to_owned()),
                read_only_hint: Some(true),
                destructive_hint: Some(false),
                idempotent_hint: Some(true),
                open_world_hint: Some(true),
            }),
        }
    }

    fn call(&self, args: Value, _ctx: ToolContext) -> BoxFuture<'_, CallToolResult> {
        Box::pin(async move {
            let parsed: GhRunViewArgs = match serde_json::from_value(args) {
                Ok(v) => v,
                Err(err) => return CallToolResult::error(format!("invalid arguments: {err}")),
            };
            let mut gh_args = vec![
                "run".to_owned(),
                "view".to_owned(),
                parsed.run_id.to_string(),
            ];
            if parsed.log_failed {
                gh_args.push("--log-failed".to_owned());
            } else {
                gh_args.push("--json".to_owned());
                gh_args.push("databaseId,displayTitle,status,conclusion,jobs,url".to_owned());
            }
            match run_gh(
                &self.registry,
                &parsed.repo,
                Capability::GitHubRead,
                &gh_args,
            )
            .await
            {
                Ok(v) => CallToolResult::json(&v),
                Err(e) => CallToolResult::error(e),
            }
        })
    }
}
