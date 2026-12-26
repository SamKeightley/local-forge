//! Sandboxed repository discovery, `.gitignore`-aware file listing, fast regex
//! code search, line-ranged reading, and surgical file editing tools.

use std::fmt::Write as _;
use std::path::Path;
use std::sync::Arc;

use ignore::WalkBuilder;
use localforge_core::{Capability, RevertStore, WorkspaceRegistry};
use localforge_mcp::{
    BoxFuture, CallToolResult, ToolAnnotations, ToolContext, ToolDefinition, ToolHandler,
};
use regex::RegexBuilder;
use serde::Deserialize;
use serde_json::{Value, json};
use similar::TextDiff;

use crate::testing::detect_ecosystems;

/// Maximum bytes read from a single file into memory (4 MiB).
/// Maximum file size permitted for read/edit/resource operations (4 MiB).
pub(crate) const MAX_READ_FILE_BYTES: u64 = 4 * 1024 * 1024;

/// Maximum number of atomic edits permitted in a single `multi_edit` call.
const MAX_MULTI_EDITS: usize = 100;

/// Maximum resulting byte length permitted for `edit_file` / `multi_edit` (4 MiB).
const MAX_EDIT_OUTPUT_BYTES: usize = 4 * 1024 * 1024;

/// Reads a regular UTF-8 text file after enforcing `max_bytes` and binary checks.
pub(crate) async fn read_bounded_utf8_file(
    path: &std::path::Path,
    max_bytes: u64,
) -> Result<String, String> {
    let meta = tokio::fs::metadata(path)
        .await
        .map_err(|err| format!("cannot stat file: {err}"))?;
    if !meta.is_file() {
        return Err("requested path is not a regular file".to_owned());
    }
    if meta.len() > max_bytes {
        return Err(format!(
            "file size ({} bytes) exceeds 4 MiB safety limit",
            meta.len()
        ));
    }
    let raw = tokio::fs::read(path)
        .await
        .map_err(|err| format!("failed to read file: {err}"))?;
    if raw.iter().take(8192).any(|b| *b == 0) {
        return Err("refusing to read binary file".to_owned());
    }
    String::from_utf8(raw).map_err(|_| "file is not valid UTF-8".to_owned())
}
/// Maximum file size scanned during `search_code` (1 MiB).
const MAX_SEARCH_FILE_BYTES: u64 = 1024 * 1024;

/// Returns all filesystem MCP tools wired with `reverts` for 1-click Undo snapshots.
pub fn tools(registry: WorkspaceRegistry, reverts: RevertStore) -> Vec<Arc<dyn ToolHandler>> {
    vec![
        Arc::new(ListReposTool {
            registry: registry.clone(),
        }),
        Arc::new(ListFilesTool {
            registry: registry.clone(),
        }),
        Arc::new(ReadFileTool {
            registry: registry.clone(),
        }),
        Arc::new(SearchCodeTool {
            registry: registry.clone(),
        }),
        Arc::new(WriteFileTool {
            registry: registry.clone(),
            reverts: reverts.clone(),
        }),
        Arc::new(EditFileTool {
            registry: registry.clone(),
            reverts: reverts.clone(),
        }),
        Arc::new(MultiEditTool {
            registry: registry.clone(),
            reverts: reverts.clone(),
        }),
        Arc::new(DeleteFileTool { registry, reverts }),
    ]
}

struct ListReposTool {
    registry: WorkspaceRegistry,
}

impl ToolHandler for ListReposTool {
    fn definition(&self) -> ToolDefinition {
        ToolDefinition {
            name: "list_repos".to_owned(),
            description: "List all enabled local repositories registered with LocalForge, including their permission tier, detected ecosystems, and description.".to_owned(),
            input_schema: json!({
                "type": "object",
                "properties": {},
                "additionalProperties": false
            }),
            annotations: Some(ToolAnnotations {
                title: Some("List Local Repositories".to_owned()),
                read_only_hint: Some(true),
                destructive_hint: Some(false),
                idempotent_hint: Some(true),
                open_world_hint: Some(false),
            }),
        }
    }

    fn call(&self, _args: Value, _ctx: ToolContext) -> BoxFuture<'_, CallToolResult> {
        Box::pin(async move {
            let repos: Vec<Value> = self
                .registry
                .list_enabled_repos()
                .into_iter()
                .map(|repo| {
                    let ecosystems = detect_ecosystems(&repo.path);
                    let is_git = repo.path.join(".git").exists();
                    json!({
                        "name": repo.name,
                        "tier": repo.tier,
                        "description": repo.description,
                        "is_git_repo": is_git,
                        "ecosystems": ecosystems,
                        "protect_env_files": repo.protect_env_files,
                    })
                })
                .collect();

            CallToolResult::json(&json!({
                "count": repos.len(),
                "repositories": repos,
            }))
        })
    }
}

#[derive(Debug, Deserialize)]
struct ListFilesArgs {
    repo: String,
    #[serde(default)]
    path: Option<String>,
    #[serde(default)]
    max_depth: Option<usize>,
    #[serde(default)]
    limit: Option<usize>,
}

struct ListFilesTool {
    registry: WorkspaceRegistry,
}

impl ToolHandler for ListFilesTool {
    fn definition(&self) -> ToolDefinition {
        ToolDefinition {
            name: "list_files".to_owned(),
            description:
                "List files and directories inside a repository, respecting .gitignore rules."
                    .to_owned(),
            input_schema: json!({
                "type": "object",
                "required": ["repo"],
                "properties": {
                    "repo": { "type": "string", "description": "Registered repository name." },
                    "path": { "type": "string", "description": "Optional relative subdirectory path." },
                    "max_depth": { "type": "integer", "minimum": 1, "maximum": 20, "description": "Maximum directory traversal depth (default 4)." },
                    "limit": { "type": "integer", "minimum": 1, "maximum": 2000, "description": "Maximum number of entries to return (default 250)." }
                },
                "additionalProperties": false
            }),
            annotations: Some(ToolAnnotations {
                title: Some("List Repository Files".to_owned()),
                read_only_hint: Some(true),
                destructive_hint: Some(false),
                idempotent_hint: Some(true),
                open_world_hint: Some(false),
            }),
        }
    }

    fn call(&self, args: Value, _ctx: ToolContext) -> BoxFuture<'_, CallToolResult> {
        Box::pin(async move {
            let parsed: ListFilesArgs = match serde_json::from_value(args) {
                Ok(v) => v,
                Err(err) => return CallToolResult::error(format!("invalid arguments: {err}")),
            };

            let (_repo, sandbox) =
                match self.registry.authorize(&parsed.repo, Capability::ReadFiles) {
                    Ok(v) => v,
                    Err(err) => return CallToolResult::error(err.to_string()),
                };

            let target = match parsed.path.as_deref() {
                Some(rel) if !rel.trim().is_empty() => match sandbox.resolve_existing(rel) {
                    Ok(p) => p.absolute().to_path_buf(),
                    Err(err) => return CallToolResult::error(err.to_string()),
                },
                _ => sandbox.root().to_path_buf(),
            };

            let max_depth = parsed.max_depth.unwrap_or(4).clamp(1, 20);
            let limit = parsed.limit.unwrap_or(250).clamp(1, 2000);
            let root = sandbox.root().to_path_buf();

            let result = tokio::task::spawn_blocking(move || {
                let mut entries = Vec::new();
                let mut truncated = false;

                let walker = WalkBuilder::new(&target)
                    .max_depth(Some(max_depth))
                    .hidden(false)
                    .git_ignore(true)
                    .git_global(true)
                    .git_exclude(true)
                    .filter_entry(|e| e.file_name() != ".git")
                    .build();

                for dent in walker.flatten() {
                    if dent.path() == root || dent.path() == target {
                        continue;
                    }
                    if entries.len() >= limit {
                        truncated = true;
                        break;
                    }
                    let Ok(rel) = dent.path().strip_prefix(&root) else {
                        continue;
                    };
                    let display = to_forward_slashes(rel);
                    let is_dir = dent.file_type().is_some_and(|ft| ft.is_dir());
                    let size = if is_dir {
                        None
                    } else {
                        dent.metadata().ok().map(|m| m.len())
                    };
                    entries.push(json!({
                        "path": display,
                        "kind": if is_dir { "dir" } else { "file" },
                        "size": size,
                    }));
                }

                entries.sort_by(|a, b| {
                    a.get("path")
                        .and_then(Value::as_str)
                        .cmp(&b.get("path").and_then(Value::as_str))
                });

                json!({
                    "repo": parsed.repo,
                    "count": entries.len(),
                    "truncated": truncated,
                    "entries": entries,
                })
            })
            .await;

            match result {
                Ok(val) => CallToolResult::json(&val),
                Err(err) => CallToolResult::error(format!("directory walk failed: {err}")),
            }
        })
    }
}

#[derive(Debug, Deserialize)]
struct ReadFileArgs {
    repo: String,
    path: String,
    #[serde(default)]
    start_line: Option<usize>,
    #[serde(default)]
    end_line: Option<usize>,
}

struct ReadFileTool {
    registry: WorkspaceRegistry,
}

impl ToolHandler for ReadFileTool {
    fn definition(&self) -> ToolDefinition {
        ToolDefinition {
            name: "read_file".to_owned(),
            description: "Read a UTF-8 file from a repository with 1-indexed line numbers. Optionally specify start_line and end_line to inspect a slice of a large file.".to_owned(),
            input_schema: json!({
                "type": "object",
                "required": ["repo", "path"],
                "properties": {
                    "repo": { "type": "string", "description": "Registered repository name." },
                    "path": { "type": "string", "description": "Relative path to the file inside the repository." },
                    "start_line": { "type": "integer", "minimum": 1, "description": "Optional 1-indexed starting line number." },
                    "end_line": { "type": "integer", "minimum": 1, "description": "Optional 1-indexed inclusive ending line number." }
                },
                "additionalProperties": false
            }),
            annotations: Some(ToolAnnotations {
                title: Some("Read File".to_owned()),
                read_only_hint: Some(true),
                destructive_hint: Some(false),
                idempotent_hint: Some(true),
                open_world_hint: Some(false),
            }),
        }
    }

    fn call(&self, args: Value, _ctx: ToolContext) -> BoxFuture<'_, CallToolResult> {
        Box::pin(async move {
            let parsed: ReadFileArgs = match serde_json::from_value(args) {
                Ok(v) => v,
                Err(err) => return CallToolResult::error(format!("invalid arguments: {err}")),
            };

            let (_repo, sandbox) =
                match self.registry.authorize(&parsed.repo, Capability::ReadFiles) {
                    Ok(v) => v,
                    Err(err) => return CallToolResult::error(err.to_string()),
                };

            let resolved = match sandbox.resolve_existing(&parsed.path) {
                Ok(p) => p,
                Err(err) => return CallToolResult::error(err.to_string()),
            };

            let text = match read_bounded_utf8_file(resolved.absolute(), MAX_READ_FILE_BYTES).await
            {
                Ok(s) => s,
                Err(msg) => return CallToolResult::error(msg),
            };

            let lines: Vec<&str> = text.lines().collect();
            let total_lines = lines.len();
            if total_lines == 0 {
                return CallToolResult::text(format!(
                    "File: {} (empty file)\n",
                    resolved.display_relative()
                ));
            }

            let start = parsed.start_line.unwrap_or(1).max(1);
            if start > total_lines {
                return CallToolResult::error(format!(
                    "start_line {start} exceeds total lines ({total_lines})"
                ));
            }

            let requested_end = parsed
                .end_line
                .unwrap_or_else(|| start.saturating_add(499).min(total_lines));
            if requested_end < start {
                return CallToolResult::error(format!(
                    "end_line ({requested_end}) must be greater than or equal to start_line ({start})"
                ));
            }
            let end = requested_end.min(total_lines);

            let mut out = format!(
                "File: {} (lines {start}..={end} of {total_lines})\n",
                resolved.display_relative()
            );
            for (offset, line) in lines[(start - 1)..end].iter().enumerate() {
                let line_no = start + offset;
                let _ = writeln!(out, "{line_no:>5} | {line}");
            }

            CallToolResult::text(out)
        })
    }
}

#[derive(Debug, Deserialize)]
struct SearchCodeArgs {
    repo: String,
    pattern: String,
    #[serde(default)]
    path: Option<String>,
    #[serde(default)]
    case_insensitive: bool,
    #[serde(default)]
    max_matches: Option<usize>,
}

struct SearchCodeTool {
    registry: WorkspaceRegistry,
}

impl ToolHandler for SearchCodeTool {
    fn definition(&self) -> ToolDefinition {
        ToolDefinition {
            name: "search_code".to_owned(),
            description: "Search code across a repository using a regular expression, respecting .gitignore files.".to_owned(),
            input_schema: json!({
                "type": "object",
                "required": ["repo", "pattern"],
                "properties": {
                    "repo": { "type": "string", "description": "Registered repository name." },
                    "pattern": { "type": "string", "description": "Regular expression pattern to search for." },
                    "path": { "type": "string", "description": "Optional relative subdirectory or file to scope the search." },
                    "case_insensitive": { "type": "boolean", "description": "Perform case-insensitive matching (default false)." },
                    "max_matches": { "type": "integer", "minimum": 1, "maximum": 500, "description": "Maximum number of matching lines to return (default 100)." }
                },
                "additionalProperties": false
            }),
            annotations: Some(ToolAnnotations {
                title: Some("Search Code".to_owned()),
                read_only_hint: Some(true),
                destructive_hint: Some(false),
                idempotent_hint: Some(true),
                open_world_hint: Some(false),
            }),
        }
    }

    fn call(&self, args: Value, _ctx: ToolContext) -> BoxFuture<'_, CallToolResult> {
        Box::pin(async move {
            let parsed: SearchCodeArgs = match serde_json::from_value(args) {
                Ok(v) => v,
                Err(err) => return CallToolResult::error(format!("invalid arguments: {err}")),
            };

            let (repo_cfg, sandbox) = match self
                .registry
                .authorize(&parsed.repo, Capability::SearchCode)
            {
                Ok(v) => v,
                Err(err) => return CallToolResult::error(err.to_string()),
            };

            let regex = match RegexBuilder::new(&parsed.pattern)
                .case_insensitive(parsed.case_insensitive)
                .size_limit(2 * 1024 * 1024)
                .build()
            {
                Ok(r) => r,
                Err(err) => return CallToolResult::error(format!("invalid regex pattern: {err}")),
            };

            let search_root = match parsed.path.as_deref() {
                Some(rel) if !rel.trim().is_empty() => match sandbox.resolve_existing(rel) {
                    Ok(p) => p.absolute().to_path_buf(),
                    Err(err) => return CallToolResult::error(err.to_string()),
                },
                _ => sandbox.root().to_path_buf(),
            };

            let max_matches = parsed.max_matches.unwrap_or(100).clamp(1, 500);
            let root = sandbox.root().to_path_buf();
            let protect_env = repo_cfg.protect_env_files;

            let result = tokio::task::spawn_blocking(move || {
                let mut matches = Vec::new();
                let mut truncated = false;

                let walker = WalkBuilder::new(&search_root)
                    .hidden(false)
                    .git_ignore(true)
                    .git_global(true)
                    .git_exclude(true)
                    .filter_entry(|e| e.file_name() != ".git")
                    .build();

                for dent in walker.flatten() {
                    if !dent.file_type().is_some_and(|ft| ft.is_file()) {
                        continue;
                    }
                    if protect_env && is_protected_env_name(dent.path()) {
                        continue;
                    }
                    let Ok(meta) = dent.metadata() else {
                        continue;
                    };
                    if meta.len() > MAX_SEARCH_FILE_BYTES {
                        continue;
                    }
                    let Ok(bytes) = std::fs::read(dent.path()) else {
                        continue;
                    };
                    if bytes.iter().take(4096).any(|b| *b == 0) {
                        continue;
                    }
                    let Ok(content) = String::from_utf8(bytes) else {
                        continue;
                    };
                    let Ok(rel) = dent.path().strip_prefix(&root) else {
                        continue;
                    };
                    let rel_str = to_forward_slashes(rel);

                    for (idx, line) in content.lines().enumerate() {
                        if regex.is_match(line) {
                            matches.push(json!({
                                "file": rel_str,
                                "line": idx + 1,
                                "text": line.trim_end(),
                            }));
                            if matches.len() >= max_matches {
                                truncated = true;
                                break;
                            }
                        }
                    }

                    if truncated {
                        break;
                    }
                }

                json!({
                    "repo": parsed.repo,
                    "pattern": parsed.pattern,
                    "match_count": matches.len(),
                    "truncated": truncated,
                    "matches": matches,
                })
            })
            .await;

            match result {
                Ok(val) => CallToolResult::json(&val),
                Err(err) => CallToolResult::error(format!("search failed: {err}")),
            }
        })
    }
}

#[derive(Debug, Deserialize)]
struct WriteFileArgs {
    repo: String,
    path: String,
    content: String,
}

struct WriteFileTool {
    registry: WorkspaceRegistry,
    reverts: RevertStore,
}

impl ToolHandler for WriteFileTool {
    fn definition(&self) -> ToolDefinition {
        ToolDefinition {
            name: "write_file".to_owned(),
            description: "Create a new file or overwrite an existing file inside a repository, creating parent directories automatically, and return a unified diff.".to_owned(),
            input_schema: json!({
                "type": "object",
                "required": ["repo", "path", "content"],
                "properties": {
                    "repo": { "type": "string", "description": "Registered repository name." },
                    "path": { "type": "string", "description": "Relative file path inside the repository." },
                    "content": { "type": "string", "description": "Full UTF-8 file contents to write." }
                },
                "additionalProperties": false
            }),
            annotations: Some(ToolAnnotations {
                title: Some("Write File".to_owned()),
                read_only_hint: Some(false),
                destructive_hint: Some(true),
                idempotent_hint: Some(true),
                open_world_hint: Some(false),
            }),
        }
    }

    fn preview(&self, args: &Value) -> BoxFuture<'_, Option<String>> {
        let raw = args.clone();
        Box::pin(async move {
            let parsed: WriteFileArgs = serde_json::from_value(raw).ok()?;
            let (_repo, sandbox) = self
                .registry
                .authorize(&parsed.repo, Capability::WriteFiles)
                .ok()?;
            let target = sandbox.resolve_for_write(&parsed.path).ok()?;
            let previous = read_bounded_utf8_file(target.absolute(), MAX_READ_FILE_BYTES)
                .await
                .unwrap_or_default();
            Some(render_unified_diff(
                &target.display_relative(),
                &previous,
                &parsed.content,
            ))
        })
    }

    fn call(&self, args: Value, ctx: ToolContext) -> BoxFuture<'_, CallToolResult> {
        Box::pin(async move {
            let parsed: WriteFileArgs = match serde_json::from_value(args) {
                Ok(v) => v,
                Err(err) => return CallToolResult::error(format!("invalid arguments: {err}")),
            };

            let (_repo, sandbox) = match self
                .registry
                .authorize(&parsed.repo, Capability::WriteFiles)
            {
                Ok(v) => v,
                Err(err) => return CallToolResult::error(err.to_string()),
            };

            let target = match sandbox.resolve_for_write(&parsed.path) {
                Ok(p) => p,
                Err(err) => return CallToolResult::error(err.to_string()),
            };

            let previous = read_bounded_utf8_file(target.absolute(), MAX_READ_FILE_BYTES)
                .await
                .unwrap_or_default();

            let revert_cp = self.reverts.snapshot_before_mutation(
                &parsed.repo,
                &target.display_relative(),
                target.absolute(),
                "write_file",
                &ctx.actor,
            );

            if let Some(parent) = target.absolute().parent()
                && let Err(err) = tokio::fs::create_dir_all(parent).await
            {
                return CallToolResult::error(format!("failed to create directories: {err}"));
            }

            if let Err(err) = tokio::fs::write(target.absolute(), parsed.content.as_bytes()).await {
                return CallToolResult::error(format!("failed to write file: {err}"));
            }
            if let Some(cp) = revert_cp {
                ctx.record_revert(cp);
            }

            let diff = render_unified_diff(&target.display_relative(), &previous, &parsed.content);
            CallToolResult::text(format!(
                "Wrote {} ({} bytes).\n\n```diff\n{diff}```",
                target.display_relative(),
                parsed.content.len()
            ))
        })
    }
}

#[derive(Debug, Deserialize)]
struct EditFileArgs {
    repo: String,
    path: String,
    old_text: String,
    new_text: String,
    #[serde(default)]
    replace_all: bool,
}

struct EditFileTool {
    registry: WorkspaceRegistry,
    reverts: RevertStore,
}

impl ToolHandler for EditFileTool {
    fn definition(&self) -> ToolDefinition {
        ToolDefinition {
            name: "edit_file".to_owned(),
            description: "Apply a surgical exact-match replacement to an existing file and return a unified diff. Fails if old_text is missing or ambiguous (unless replace_all is true).".to_owned(),
            input_schema: json!({
                "type": "object",
                "required": ["repo", "path", "old_text", "new_text"],
                "properties": {
                    "repo": { "type": "string", "description": "Registered repository name." },
                    "path": { "type": "string", "description": "Relative file path inside the repository." },
                    "old_text": { "type": "string", "description": "Exact existing text to replace." },
                    "new_text": { "type": "string", "description": "Replacement text." },
                    "replace_all": { "type": "boolean", "description": "Replace every occurrence instead of requiring a unique match (default false)." }
                },
                "additionalProperties": false
            }),
            annotations: Some(ToolAnnotations {
                title: Some("Edit File".to_owned()),
                read_only_hint: Some(false),
                destructive_hint: Some(false),
                idempotent_hint: Some(false),
                open_world_hint: Some(false),
            }),
        }
    }

    fn preview(&self, args: &Value) -> BoxFuture<'_, Option<String>> {
        let raw = args.clone();
        Box::pin(async move {
            let parsed: EditFileArgs = serde_json::from_value(raw).ok()?;
            if parsed.old_text.is_empty() {
                return None;
            }
            let (_repo, sandbox) = self
                .registry
                .authorize(&parsed.repo, Capability::WriteFiles)
                .ok()?;
            let target = sandbox.resolve_existing(&parsed.path).ok()?;
            let original = read_bounded_utf8_file(target.absolute(), MAX_READ_FILE_BYTES)
                .await
                .ok()?;
            let count = original.matches(&parsed.old_text).count();
            if count == 0 || (count > 1 && !parsed.replace_all) {
                return None;
            }
            let effective_reps = if parsed.replace_all { count } else { 1 };
            if projected_replaced_len(
                original.len(),
                parsed.old_text.len(),
                parsed.new_text.len(),
                effective_reps,
            ) > MAX_EDIT_OUTPUT_BYTES
            {
                return None;
            }
            let updated = if parsed.replace_all {
                original.replace(&parsed.old_text, &parsed.new_text)
            } else {
                original.replacen(&parsed.old_text, &parsed.new_text, 1)
            };
            Some(render_unified_diff(
                &target.display_relative(),
                &original,
                &updated,
            ))
        })
    }

    fn call(&self, args: Value, ctx: ToolContext) -> BoxFuture<'_, CallToolResult> {
        Box::pin(async move {
            let parsed: EditFileArgs = match serde_json::from_value(args) {
                Ok(v) => v,
                Err(err) => return CallToolResult::error(format!("invalid arguments: {err}")),
            };

            if parsed.old_text.is_empty() {
                return CallToolResult::error("old_text must not be empty");
            }

            let (_repo, sandbox) = match self
                .registry
                .authorize(&parsed.repo, Capability::WriteFiles)
            {
                Ok(v) => v,
                Err(err) => return CallToolResult::error(err.to_string()),
            };

            let target = match sandbox.resolve_existing(&parsed.path) {
                Ok(p) => p,
                Err(err) => return CallToolResult::error(err.to_string()),
            };

            let original =
                match read_bounded_utf8_file(target.absolute(), MAX_READ_FILE_BYTES).await {
                    Ok(s) => s,
                    Err(msg) => return CallToolResult::error(msg),
                };

            let count = original.matches(&parsed.old_text).count();
            if count == 0 {
                return CallToolResult::error(format!(
                    "old_text was not found in '{}'",
                    target.display_relative()
                ));
            }
            if count > 1 && !parsed.replace_all {
                return CallToolResult::error(format!(
                    "old_text matched {count} times in '{}'; include more surrounding context or set replace_all=true",
                    target.display_relative()
                ));
            }

            let effective_reps = if parsed.replace_all { count } else { 1 };
            let projected_len = projected_replaced_len(
                original.len(),
                parsed.old_text.len(),
                parsed.new_text.len(),
                effective_reps,
            );
            if projected_len > MAX_EDIT_OUTPUT_BYTES {
                return CallToolResult::error("edited file would exceed 4 MiB safety limit");
            }

            let updated = if parsed.replace_all {
                original.replace(&parsed.old_text, &parsed.new_text)
            } else {
                original.replacen(&parsed.old_text, &parsed.new_text, 1)
            };

            let revert_cp = self.reverts.snapshot_before_mutation(
                &parsed.repo,
                &target.display_relative(),
                target.absolute(),
                "edit_file",
                &ctx.actor,
            );
            if let Err(err) = tokio::fs::write(target.absolute(), updated.as_bytes()).await {
                return CallToolResult::error(format!("failed to write edited file: {err}"));
            }
            if let Some(cp) = revert_cp {
                ctx.record_revert(cp);
            }

            let diff = render_unified_diff(&target.display_relative(), &original, &updated);
            CallToolResult::text(format!(
                "Edited {} ({count} replacement{}).\n\n```diff\n{diff}```",
                target.display_relative(),
                if count == 1 { "" } else { "s" }
            ))
        })
    }
}

#[derive(Debug, Deserialize)]
struct MultiEditItem {
    old_text: String,
    new_text: String,
    #[serde(default)]
    replace_all: bool,
}

#[derive(Debug, Deserialize)]
struct MultiEditArgs {
    repo: String,
    path: String,
    edits: Vec<MultiEditItem>,
}

struct MultiEditTool {
    registry: WorkspaceRegistry,
    reverts: RevertStore,
}

impl ToolHandler for MultiEditTool {
    fn definition(&self) -> ToolDefinition {
        ToolDefinition {
            name: "multi_edit".to_owned(),
            description: "Atomically apply multiple exact-match replacements to a single file in order and return a unified diff. If any edit fails, the file is left unchanged.".to_owned(),
            input_schema: json!({
                "type": "object",
                "required": ["repo", "path", "edits"],
                "properties": {
                    "repo": { "type": "string", "description": "Registered repository name." },
                    "path": { "type": "string", "description": "Relative file path inside the repository." },
                    "edits": {
                        "type": "array",
                        "minItems": 1,
                        "items": {
                            "type": "object",
                            "required": ["old_text", "new_text"],
                            "properties": {
                                "old_text": { "type": "string", "description": "Exact existing text to replace." },
                                "new_text": { "type": "string", "description": "Replacement text." },
                                "replace_all": { "type": "boolean", "description": "Replace every occurrence (default false)." }
                            },
                            "additionalProperties": false
                        },
                        "description": "Ordered list of surgical edits to apply atomically."
                    }
                },
                "additionalProperties": false
            }),
            annotations: Some(ToolAnnotations {
                title: Some("Multi-Edit File".to_owned()),
                read_only_hint: Some(false),
                destructive_hint: Some(false),
                idempotent_hint: Some(false),
                open_world_hint: Some(false),
            }),
        }
    }

    fn preview(&self, args: &Value) -> BoxFuture<'_, Option<String>> {
        let raw = args.clone();
        Box::pin(async move {
            let parsed: MultiEditArgs = serde_json::from_value(raw).ok()?;
            if parsed.edits.is_empty() || parsed.edits.len() > MAX_MULTI_EDITS {
                return None;
            }
            let (_repo, sandbox) = self
                .registry
                .authorize(&parsed.repo, Capability::WriteFiles)
                .ok()?;
            let target = sandbox.resolve_existing(&parsed.path).ok()?;
            let original = read_bounded_utf8_file(target.absolute(), MAX_READ_FILE_BYTES)
                .await
                .ok()?;
            let mut working = original.clone();
            for edit in &parsed.edits {
                if edit.old_text.is_empty() {
                    return None;
                }
                let count = working.matches(&edit.old_text).count();
                if count == 0 || (count > 1 && !edit.replace_all) {
                    return None;
                }
                let effective = if edit.replace_all { count } else { 1 };
                if projected_replaced_len(
                    working.len(),
                    edit.old_text.len(),
                    edit.new_text.len(),
                    effective,
                ) > MAX_EDIT_OUTPUT_BYTES
                {
                    return None;
                }
                working = if edit.replace_all {
                    working.replace(&edit.old_text, &edit.new_text)
                } else {
                    working.replacen(&edit.old_text, &edit.new_text, 1)
                };
            }
            Some(render_unified_diff(
                &target.display_relative(),
                &original,
                &working,
            ))
        })
    }

    fn call(&self, args: Value, ctx: ToolContext) -> BoxFuture<'_, CallToolResult> {
        Box::pin(async move {
            let parsed: MultiEditArgs = match serde_json::from_value(args) {
                Ok(v) => v,
                Err(err) => return CallToolResult::error(format!("invalid arguments: {err}")),
            };
            if parsed.edits.is_empty() {
                return CallToolResult::error("edits array must contain at least one edit");
            }
            if parsed.edits.len() > MAX_MULTI_EDITS {
                return CallToolResult::error(format!(
                    "edits array exceeds maximum of {MAX_MULTI_EDITS} edits per call"
                ));
            }

            let (_repo, sandbox) = match self
                .registry
                .authorize(&parsed.repo, Capability::WriteFiles)
            {
                Ok(v) => v,
                Err(err) => return CallToolResult::error(err.to_string()),
            };

            let target = match sandbox.resolve_existing(&parsed.path) {
                Ok(p) => p,
                Err(err) => return CallToolResult::error(err.to_string()),
            };

            let original =
                match read_bounded_utf8_file(target.absolute(), MAX_READ_FILE_BYTES).await {
                    Ok(s) => s,
                    Err(msg) => return CallToolResult::error(msg),
                };

            let mut working = original.clone();
            let mut total_replacements = 0_usize;

            for (idx, edit) in parsed.edits.iter().enumerate() {
                if edit.old_text.is_empty() {
                    return CallToolResult::error(format!(
                        "edit[{idx}] failed: old_text must not be empty (file unchanged)"
                    ));
                }
                let count = working.matches(&edit.old_text).count();
                if count == 0 {
                    return CallToolResult::error(format!(
                        "edit[{idx}] failed: old_text was not found in '{}' (file unchanged)",
                        target.display_relative()
                    ));
                }
                if count > 1 && !edit.replace_all {
                    return CallToolResult::error(format!(
                        "edit[{idx}] failed: old_text matched {count} times; provide more context or set replace_all=true (file unchanged)"
                    ));
                }
                let effective_reps = if edit.replace_all { count } else { 1 };
                let projected = projected_replaced_len(
                    working.len(),
                    edit.old_text.len(),
                    edit.new_text.len(),
                    effective_reps,
                );
                if projected > MAX_EDIT_OUTPUT_BYTES {
                    return CallToolResult::error(format!(
                        "edit[{idx}] failed: resulting file would exceed 4 MiB safety limit (file unchanged)"
                    ));
                }
                working = if edit.replace_all {
                    working.replace(&edit.old_text, &edit.new_text)
                } else {
                    working.replacen(&edit.old_text, &edit.new_text, 1)
                };
                total_replacements += count;
            }

            let revert_cp = self.reverts.snapshot_before_mutation(
                &parsed.repo,
                &target.display_relative(),
                target.absolute(),
                "multi_edit",
                &ctx.actor,
            );
            if let Err(err) = tokio::fs::write(target.absolute(), working.as_bytes()).await {
                return CallToolResult::error(format!("failed to write edited file: {err}"));
            }
            if let Some(cp) = revert_cp {
                ctx.record_revert(cp);
            }

            let diff = render_unified_diff(&target.display_relative(), &original, &working);
            CallToolResult::text(format!(
                "Applied {} edits ({total_replacements} total replacements) to {}.\n\n```diff\n{diff}```",
                parsed.edits.len(),
                target.display_relative()
            ))
        })
    }
}

#[derive(Debug, Deserialize)]
struct DeleteFileArgs {
    repo: String,
    path: String,
}

struct DeleteFileTool {
    registry: WorkspaceRegistry,
    reverts: RevertStore,
}

impl ToolHandler for DeleteFileTool {
    fn definition(&self) -> ToolDefinition {
        ToolDefinition {
            name: "delete_file".to_owned(),
            description: "Delete a single file inside a repository.".to_owned(),
            input_schema: json!({
                "type": "object",
                "required": ["repo", "path"],
                "properties": {
                    "repo": { "type": "string", "description": "Registered repository name." },
                    "path": { "type": "string", "description": "Relative path of the file to delete." }
                },
                "additionalProperties": false
            }),
            annotations: Some(ToolAnnotations {
                title: Some("Delete File".to_owned()),
                read_only_hint: Some(false),
                destructive_hint: Some(true),
                idempotent_hint: Some(false),
                open_world_hint: Some(false),
            }),
        }
    }

    fn preview(&self, args: &Value) -> BoxFuture<'_, Option<String>> {
        let raw = args.clone();
        Box::pin(async move {
            let parsed: DeleteFileArgs = serde_json::from_value(raw).ok()?;
            let (_repo, sandbox) = self
                .registry
                .authorize(&parsed.repo, Capability::WriteFiles)
                .ok()?;
            let target = sandbox.resolve_existing(&parsed.path).ok()?;
            Some(
                read_bounded_utf8_file(target.absolute(), MAX_READ_FILE_BYTES)
                    .await
                    .map_or_else(
                        |_| format!("DELETE {}", target.display_relative()),
                        |text| render_unified_diff(&target.display_relative(), &text, ""),
                    ),
            )
        })
    }

    fn call(&self, args: Value, ctx: ToolContext) -> BoxFuture<'_, CallToolResult> {
        Box::pin(async move {
            let parsed: DeleteFileArgs = match serde_json::from_value(args) {
                Ok(v) => v,
                Err(err) => return CallToolResult::error(format!("invalid arguments: {err}")),
            };

            let (_repo, sandbox) = match self
                .registry
                .authorize(&parsed.repo, Capability::WriteFiles)
            {
                Ok(v) => v,
                Err(err) => return CallToolResult::error(err.to_string()),
            };

            let target = match sandbox.resolve_existing(&parsed.path) {
                Ok(p) => p,
                Err(err) => return CallToolResult::error(err.to_string()),
            };

            if !target.absolute().is_file() {
                return CallToolResult::error("delete_file only removes regular files");
            }

            let revert_cp = self.reverts.snapshot_before_mutation(
                &parsed.repo,
                &target.display_relative(),
                target.absolute(),
                "delete_file",
                &ctx.actor,
            );

            match tokio::fs::remove_file(target.absolute()).await {
                Ok(()) => {
                    if let Some(cp) = revert_cp {
                        ctx.record_revert(cp);
                    }
                    CallToolResult::text(format!("Deleted {}.", target.display_relative()))
                }
                Err(err) => CallToolResult::error(format!("failed to delete file: {err}")),
            }
        })
    }
}

fn render_unified_diff(path: &str, old: &str, new: &str) -> String {
    let diff = TextDiff::from_lines(old, new);
    let mut rendered = diff
        .unified_diff()
        .context_radius(3)
        .header(&format!("a/{path}"), &format!("b/{path}"))
        .to_string();
    if rendered.len() > 16_384 {
        let mut cut = 16_384;
        while cut > 0 && !rendered.is_char_boundary(cut) {
            cut -= 1;
        }
        rendered.truncate(cut);
        rendered.push_str("\n... [diff truncated]\n");
    }
    rendered
}

fn to_forward_slashes(path: &Path) -> String {
    path.components()
        .filter_map(|c| match c {
            std::path::Component::Normal(s) => Some(s.to_string_lossy().into_owned()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("/")
}

fn is_protected_env_name(path: &Path) -> bool {
    let Some(name) = path.file_name() else {
        return false;
    };
    let lower = name.to_string_lossy().to_ascii_lowercase();
    let is_example =
        lower.ends_with(".example") || lower.ends_with(".sample") || lower.ends_with(".template");
    (lower == ".env" || lower.starts_with(".env.")) && !is_example
}

const fn projected_replaced_len(
    current_len: usize,
    old_len: usize,
    new_len: usize,
    replacements: usize,
) -> usize {
    if new_len >= old_len {
        let growth = (new_len - old_len).saturating_mul(replacements);
        current_len.saturating_add(growth)
    } else {
        let shrink = (old_len - new_len).saturating_mul(replacements);
        current_len.saturating_sub(shrink)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn projected_replaced_len_detects_exponential_growth() {
        assert!(projected_replaced_len(1024, 1, 1000, 5000) > MAX_EDIT_OUTPUT_BYTES);
        assert_eq!(projected_replaced_len(100, 10, 5, 2), 90);
    }
}
