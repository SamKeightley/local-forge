//! Sandboxed Git Worktree isolation tools (`git_worktree_create`,
//! `git_worktree_list`, `git_worktree_remove`).
//!
//! Allows cloud AI agents (or the Desktop UI) to spin up an isolated working
//! copy under `<repo>/.localforge-worktrees/<name>`—automatically excluded via
//! `.git/info/exclude` and auto-registered as `<repo>--wt-<name>`—so agents can
//! edit files and run tests without touching the developer's active checkout.

use std::path::Path;
use std::sync::Arc;

use localforge_core::{Capability, CoreResult, WorkspaceRegistry};
use localforge_mcp::{
    BoxFuture, CallToolResult, ToolAnnotations, ToolContext, ToolDefinition, ToolHandler,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::exec::run_subprocess;

/// Hidden directory inside a repository holding LocalForge-managed worktrees.
pub const WORKTREES_DIR: &str = ".localforge-worktrees";

/// Returns the 3 Git Worktree MCP tools.
pub fn tools(registry: WorkspaceRegistry) -> Vec<Arc<dyn ToolHandler>> {
    vec![
        Arc::new(GitWorktreeListTool {
            registry: registry.clone(),
        }),
        Arc::new(GitWorktreeCreateTool {
            registry: registry.clone(),
        }),
        Arc::new(GitWorktreeRemoveTool { registry }),
    ]
}

/// Summary of an active Git worktree entry.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorktreeInfo {
    /// Filesystem path of the worktree.
    pub path: String,
    /// Checked-out commit SHA.
    pub head: String,
    /// Checked-out branch ref (if not detached).
    pub branch: Option<String>,
    /// Registered `LocalForge` repository alias if managed under `.localforge-worktrees/`.
    pub managed_alias: Option<String>,
}

/// Creates a managed Git worktree at `<repo>/.localforge-worktrees/<name>` on
/// branch `lf/<name>`, adds `.localforge-worktrees/` to `.git/info/exclude`,
/// and registers it in `registry` as `<repo>--wt-<name>`.
///
/// # Errors
///
/// Returns an error string if validation, `git worktree add`, or registration fails.
pub async fn create_managed_worktree(
    registry: &WorkspaceRegistry,
    repo_name: &str,
    worktree_name: &str,
    base_ref: Option<&str>,
) -> Result<Value, String> {
    let slug = worktree_name.trim();
    if !is_safe_worktree_slug(slug) {
        return Err(
            "invalid worktree name: use 1..=32 ASCII alphanumeric, '-', or '_' characters (no leading '-' or '.')"
                .to_owned(),
        );
    }
    if repo_name.contains("--wt-") {
        return Err("cannot nest a worktree inside another managed worktree".to_owned());
    }

    let clean_base = match base_ref.map(str::trim).filter(|s| !s.is_empty()) {
        Some(b) if is_safe_git_base_ref(b) => Some(b),
        Some(_) => return Err("invalid base_ref".to_owned()),
        None => None,
    };

    let (parent_cfg, sandbox) = registry
        .authorize(repo_name, Capability::GitWriteLocal)
        .map_err(|e| e.to_string())?;

    let alias = format!("{repo_name}--wt-{slug}");
    if alias.len() > 64 {
        return Err("combined `<repo>--wt-<name>` alias exceeds 64 characters".to_owned());
    }
    if registry.list_repos().iter().any(|r| r.name == alias) {
        return Err(format!("repository alias '{alias}' is already registered"));
    }

    let wt_parent = sandbox.root().join(WORKTREES_DIR);
    if let Ok(meta) = std::fs::symlink_metadata(&wt_parent)
        && (meta.file_type().is_symlink() || !meta.is_dir())
    {
        return Err(format!(
            "refusing to use non-directory or symlinked {WORKTREES_DIR}"
        ));
    }

    // Validate containment through WorkspaceSandbox before touching disk.
    let wt_rel = format!("{WORKTREES_DIR}/{slug}");
    let pre_target = sandbox
        .resolve_for_write(&wt_rel)
        .map_err(|e| e.to_string())?;
    if std::fs::symlink_metadata(pre_target.absolute()).is_ok() {
        return Err(format!(
            "worktree path '{}' already exists",
            pre_target.display_relative()
        ));
    }

    ensure_local_git_exclude(sandbox.root());

    tokio::fs::create_dir_all(&wt_parent)
        .await
        .map_err(|e| format!("failed creating {WORKTREES_DIR}: {e}"))?;

    if let Ok(meta) = std::fs::symlink_metadata(&wt_parent)
        && (meta.file_type().is_symlink() || !meta.is_dir())
    {
        return Err(format!("refusing to use symlinked {WORKTREES_DIR}"));
    }

    let wt_target = sandbox
        .resolve_for_write(&wt_rel)
        .map_err(|e| e.to_string())?;
    let wt_path = wt_target.absolute().to_path_buf();
    let branch_name = format!("lf/{slug}");

    let mut args = vec![
        "worktree".to_owned(),
        "add".to_owned(),
        "-b".to_owned(),
        branch_name.clone(),
        wt_path.to_string_lossy().into_owned(),
    ];
    if let Some(base) = clean_base {
        args.push(base.to_owned());
    }

    let policy = registry.command_policy();
    let out = run_subprocess(
        "git",
        &args,
        sandbox.root(),
        policy.timeout_secs,
        policy.max_output_bytes,
    )
    .await?;
    if !out.success {
        return Err(format!("git worktree add failed: {}", out.stderr.trim()));
    }

    let desc = Some(format!(
        "Isolated worktree '{branch_name}' of '{repo_name}'"
    ));
    register_worktree_in_registry(registry, &alias, wt_path.clone(), &parent_cfg, desc)
        .map_err(|e| e.to_string())?;

    Ok(json!({
        "parent_repo": repo_name,
        "worktree_repo_alias": alias,
        "branch": branch_name,
        "path": wt_path.display().to_string(),
        "tier": parent_cfg.tier,
    }))
}

fn register_worktree_in_registry(
    registry: &WorkspaceRegistry,
    alias: &str,
    wt_path: std::path::PathBuf,
    parent_cfg: &localforge_core::RepositoryConfig,
    desc: Option<String>,
) -> CoreResult<()> {
    let _ = registry.add_repo(alias.to_owned(), wt_path, parent_cfg.tier, desc)?;
    let _ = registry.update_repo(
        alias,
        Some(true),
        Some(parent_cfg.tier),
        Some(parent_cfg.protect_env_files),
        Some(parent_cfg.require_approval),
    )?;
    Ok(())
}

/// Removes a LocalForge-managed worktree under `<repo>/.localforge-worktrees/<name>`
/// and unregisters its `<repo>--wt-<name>` alias.
///
/// # Errors
///
/// Returns an error string if the name is invalid or `git worktree remove` fails.
pub async fn remove_managed_worktree(
    registry: &WorkspaceRegistry,
    repo_name: &str,
    worktree_name: &str,
) -> Result<Value, String> {
    let slug = worktree_name.trim();
    if !is_safe_worktree_slug(slug) {
        return Err("invalid worktree name".to_owned());
    }
    let (_parent_cfg, sandbox) = registry
        .authorize(repo_name, Capability::GitWriteLocal)
        .map_err(|e| e.to_string())?;

    let wt_parent = sandbox.root().join(WORKTREES_DIR);
    if let Ok(meta) = std::fs::symlink_metadata(&wt_parent)
        && meta.file_type().is_symlink()
    {
        return Err(format!("refusing to traverse symlinked {WORKTREES_DIR}"));
    }
    let direct_wt = wt_parent.join(slug);
    if let Ok(meta) = std::fs::symlink_metadata(&direct_wt)
        && meta.file_type().is_symlink()
    {
        return Err("refusing to remove symlinked worktree entry".to_owned());
    }
    let resolved = sandbox
        .resolve_existing(&format!("{WORKTREES_DIR}/{slug}"))
        .map_err(|e| e.to_string())?;

    let args = vec![
        "worktree".to_owned(),
        "remove".to_owned(),
        "--force".to_owned(),
        resolved.absolute().to_string_lossy().into_owned(),
    ];
    let policy = registry.command_policy();
    let out = run_subprocess(
        "git",
        &args,
        sandbox.root(),
        policy.timeout_secs,
        policy.max_output_bytes,
    )
    .await?;
    if !out.success {
        return Err(format!("git worktree remove failed: {}", out.stderr.trim()));
    }

    let alias = format!("{repo_name}--wt-{slug}");
    let _ = registry.remove_repo(&alias);

    Ok(json!({
        "parent_repo": repo_name,
        "removed_worktree": slug,
        "unregistered_alias": alias,
    }))
}

fn ensure_local_git_exclude(repo_root: &Path) {
    let git_dir = repo_root.join(".git");
    let Ok(git_meta) = std::fs::symlink_metadata(&git_dir) else {
        return;
    };
    if git_meta.file_type().is_symlink() || !git_meta.is_dir() {
        return;
    }
    let info_dir = git_dir.join("info");
    if let Ok(info_meta) = std::fs::symlink_metadata(&info_dir)
        && (info_meta.file_type().is_symlink() || !info_meta.is_dir())
    {
        return;
    }
    let exclude_path = info_dir.join("exclude");
    if let Ok(ex_meta) = std::fs::symlink_metadata(&exclude_path)
        && ex_meta.file_type().is_symlink()
    {
        return;
    }
    let entry = format!("/{WORKTREES_DIR}/");
    let existing = std::fs::read_to_string(&exclude_path).unwrap_or_default();
    if existing.lines().any(|l| l.trim() == entry) {
        return;
    }
    let _ = std::fs::create_dir_all(&info_dir);
    let mut updated = existing;
    if !updated.is_empty() && !updated.ends_with('\n') {
        updated.push('\n');
    }
    updated.push_str(&entry);
    updated.push('\n');
    let _ = std::fs::write(&exclude_path, updated);
}

fn is_safe_worktree_slug(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 32
        && !name.starts_with('-')
        && !name.starts_with('.')
        && !name.contains("..")
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
}

fn is_safe_git_base_ref(base: &str) -> bool {
    !base.is_empty()
        && base.len() <= 128
        && !base.starts_with('-')
        && !base.starts_with('.')
        && !base.ends_with('.')
        && !base.ends_with('/')
        && !base.contains("..")
        && !base.contains("//")
        && !base.contains("@{")
        && !Path::new(base)
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("lock"))
        && base
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'/' | b'-' | b'_' | b'.'))
}

#[derive(Debug, Deserialize)]
struct WorktreeListArgs {
    repo: String,
}

struct GitWorktreeListTool {
    registry: WorkspaceRegistry,
}

impl ToolHandler for GitWorktreeListTool {
    fn definition(&self) -> ToolDefinition {
        ToolDefinition {
            name: "git_worktree_list".to_owned(),
            description: "List active Git worktrees for a repository, including any isolated LocalForge agent worktrees (`<repo>--wt-<name>`).".to_owned(),
            input_schema: json!({
                "type": "object",
                "required": ["repo"],
                "properties": {
                    "repo": { "type": "string", "description": "Registered repository name." }
                },
                "additionalProperties": false
            }),
            annotations: Some(ToolAnnotations {
                title: Some("Git Worktree List".to_owned()),
                read_only_hint: Some(true),
                destructive_hint: Some(false),
                idempotent_hint: Some(true),
                open_world_hint: Some(false),
            }),
        }
    }

    fn call(&self, args: Value, _ctx: ToolContext) -> BoxFuture<'_, CallToolResult> {
        Box::pin(async move {
            let parsed: WorktreeListArgs = match serde_json::from_value(args) {
                Ok(v) => v,
                Err(err) => return CallToolResult::error(format!("invalid arguments: {err}")),
            };
            let (_cfg, sandbox) = match self.registry.authorize(&parsed.repo, Capability::GitRead) {
                Ok(v) => v,
                Err(err) => return CallToolResult::error(err.to_string()),
            };
            let cmd_args = vec![
                "worktree".to_owned(),
                "list".to_owned(),
                "--porcelain".to_owned(),
            ];
            let policy = self.registry.command_policy();
            match run_subprocess(
                "git",
                &cmd_args,
                sandbox.root(),
                policy.timeout_secs,
                policy.max_output_bytes,
            )
            .await
            {
                Ok(out) if out.success => {
                    let worktrees = parse_porcelain_worktrees(&out.stdout, &parsed.repo);
                    CallToolResult::json(&json!({
                        "repo": parsed.repo,
                        "worktrees": worktrees,
                    }))
                }
                Ok(out) => CallToolResult::error(out.stderr),
                Err(err) => CallToolResult::error(err),
            }
        })
    }
}

fn parse_porcelain_worktrees(stdout: &str, parent_repo: &str) -> Vec<WorktreeInfo> {
    let mut list = Vec::new();
    let mut path = String::new();
    let mut head = String::new();
    let mut branch: Option<String> = None;

    let flush = |list: &mut Vec<WorktreeInfo>,
                 path: &mut String,
                 head: &mut String,
                 branch: &mut Option<String>| {
        if path.is_empty() {
            return;
        }
        let normalized = path.replace('\\', "/");
        let marker = format!("/{WORKTREES_DIR}/");
        let managed_alias = normalized.split_once(&marker).map(|(_, slug)| {
            let clean = slug.trim_matches('/');
            format!("{parent_repo}--wt-{clean}")
        });
        list.push(WorktreeInfo {
            path: std::mem::take(path),
            head: std::mem::take(head),
            branch: branch.take(),
            managed_alias,
        });
    };

    for line in stdout.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            flush(&mut list, &mut path, &mut head, &mut branch);
        } else if let Some(p) = trimmed.strip_prefix("worktree ") {
            p.clone_into(&mut path);
        } else if let Some(h) = trimmed.strip_prefix("HEAD ") {
            h.clone_into(&mut head);
        } else if let Some(b) = trimmed.strip_prefix("branch ") {
            branch = Some(b.strip_prefix("refs/heads/").unwrap_or(b).to_owned());
        }
    }
    flush(&mut list, &mut path, &mut head, &mut branch);
    list
}

#[derive(Debug, Deserialize)]
struct WorktreeCreateArgs {
    repo: String,
    name: String,
    #[serde(default)]
    base_ref: Option<String>,
}

struct GitWorktreeCreateTool {
    registry: WorkspaceRegistry,
}

impl ToolHandler for GitWorktreeCreateTool {
    fn definition(&self) -> ToolDefinition {
        ToolDefinition {
            name: "git_worktree_create".to_owned(),
            description: "Create an isolated Git worktree on branch `lf/<name>` and auto-register it as `<repo>--wt-<name>` so you can edit files and run tests without touching the user's main working directory.".to_owned(),
            input_schema: json!({
                "type": "object",
                "required": ["repo", "name"],
                "properties": {
                    "repo": { "type": "string", "description": "Parent registered repository name." },
                    "name": { "type": "string", "description": "Short worktree slug (alphanumeric, '-', '_'; e.g. 'refactor-auth')." },
                    "base_ref": { "type": "string", "description": "Optional starting branch or commit (defaults to HEAD)." }
                },
                "additionalProperties": false
            }),
            annotations: Some(ToolAnnotations {
                title: Some("Create Isolated Git Worktree".to_owned()),
                read_only_hint: Some(false),
                destructive_hint: Some(false),
                idempotent_hint: Some(false),
                open_world_hint: Some(false),
            }),
        }
    }

    fn preview(&self, args: &Value) -> BoxFuture<'_, Option<String>> {
        let preview = serde_json::from_value::<WorktreeCreateArgs>(args.clone())
            .ok()
            .map(|p| {
                let base = p.base_ref.unwrap_or_else(|| "HEAD".to_owned());
                format!(
                    "$ git worktree add -b lf/{name} {WORKTREES_DIR}/{name} {base}\n(auto-registers repo alias '{repo}--wt-{name}')",
                    name = p.name,
                    repo = p.repo
                )
            });
        Box::pin(async move { preview })
    }

    fn call(&self, args: Value, ctx: ToolContext) -> BoxFuture<'_, CallToolResult> {
        Box::pin(async move {
            let parsed: WorktreeCreateArgs = match serde_json::from_value(args) {
                Ok(v) => v,
                Err(err) => return CallToolResult::error(format!("invalid arguments: {err}")),
            };
            match create_managed_worktree(
                &self.registry,
                &parsed.repo,
                &parsed.name,
                parsed.base_ref.as_deref(),
            )
            .await
            {
                Ok(val) => {
                    ctx.notify_resources_changed();
                    CallToolResult::json(&val)
                }
                Err(err) => CallToolResult::error(err),
            }
        })
    }
}

#[derive(Debug, Deserialize)]
struct WorktreeRemoveArgs {
    repo: String,
    name: String,
}

struct GitWorktreeRemoveTool {
    registry: WorkspaceRegistry,
}

impl ToolHandler for GitWorktreeRemoveTool {
    fn definition(&self) -> ToolDefinition {
        ToolDefinition {
            name: "git_worktree_remove".to_owned(),
            description: "Remove a LocalForge-managed isolated worktree (`<repo>/.localforge-worktrees/<name>`) and unregister its `<repo>--wt-<name>` alias.".to_owned(),
            input_schema: json!({
                "type": "object",
                "required": ["repo", "name"],
                "properties": {
                    "repo": { "type": "string", "description": "Parent registered repository name." },
                    "name": { "type": "string", "description": "Managed worktree slug to remove." }
                },
                "additionalProperties": false
            }),
            annotations: Some(ToolAnnotations {
                title: Some("Remove Isolated Git Worktree".to_owned()),
                read_only_hint: Some(false),
                destructive_hint: Some(true),
                idempotent_hint: Some(false),
                open_world_hint: Some(false),
            }),
        }
    }

    fn preview(&self, args: &Value) -> BoxFuture<'_, Option<String>> {
        let preview = serde_json::from_value::<WorktreeRemoveArgs>(args.clone())
            .ok()
            .map(|p| {
                format!(
                    "$ git worktree remove --force {WORKTREES_DIR}/{name}\n(unregisters '{repo}--wt-{name}')",
                    name = p.name,
                    repo = p.repo
                )
            });
        Box::pin(async move { preview })
    }

    fn call(&self, args: Value, ctx: ToolContext) -> BoxFuture<'_, CallToolResult> {
        Box::pin(async move {
            let parsed: WorktreeRemoveArgs = match serde_json::from_value(args) {
                Ok(v) => v,
                Err(err) => return CallToolResult::error(format!("invalid arguments: {err}")),
            };
            match remove_managed_worktree(&self.registry, &parsed.repo, &parsed.name).await {
                Ok(val) => {
                    ctx.notify_resources_changed();
                    CallToolResult::json(&val)
                }
                Err(err) => CallToolResult::error(err),
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn worktree_slug_and_porcelain_parser_behave_safely() {
        assert!(is_safe_worktree_slug("feat-auth"));
        assert!(!is_safe_worktree_slug("feat-auth "));
        assert!(!is_safe_worktree_slug("../escape"));
        assert!(!is_safe_worktree_slug("-flag"));
        assert!(!is_safe_worktree_slug(".hidden"));

        assert!(is_safe_git_base_ref("main"));
        assert!(is_safe_git_base_ref("origin/release-1.2"));
        assert!(!is_safe_git_base_ref("--force"));
        assert!(!is_safe_git_base_ref(" --force"));
        assert!(!is_safe_git_base_ref("main..dev"));
        assert!(!is_safe_git_base_ref("HEAD:secret"));

        let sample = "\
worktree /repo
HEAD 1111111
branch refs/heads/main

worktree /repo/.localforge-worktrees/agent1
HEAD 2222222
branch refs/heads/lf/agent1
";
        let parsed = parse_porcelain_worktrees(sample, "app");
        assert_eq!(parsed.len(), 2);
        assert_eq!(parsed[0].managed_alias, None);
        assert_eq!(parsed[1].managed_alias.as_deref(), Some("app--wt-agent1"));
        assert_eq!(parsed[1].branch.as_deref(), Some("lf/agent1"));
    }
}
