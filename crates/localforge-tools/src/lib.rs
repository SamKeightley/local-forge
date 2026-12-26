//! High-capability MCP tool, resource, and prompt implementations for `LocalForge`.
//!
//! Every tool enforces:
//! - Strict repository registration & enabled checks via [`WorkspaceRegistry`]
//! - Per-repository [`localforge_core::PermissionTier`] capability guards
//! - Canonical path sandboxing via [`localforge_core::WorkspaceSandbox`]
//! - Pre-execution unified diff / command previews for interactive approvals
//! - Pre-mutation file snapshots in [`localforge_core::RevertStore`] for 1-click Undo
//! - Direct argument-vector subprocess execution (never invoking a shell)
//! - Execution timeouts and bounded output sizes

#![forbid(unsafe_code)]

pub mod exec;
pub mod fs;
pub mod git;
pub mod github;
pub mod intel;
pub mod prompts;
pub mod resources;
pub mod testing;
pub mod worktree;

use std::sync::Arc;

use localforge_core::{ApprovalBroker, AuditLog, RevertStore, WorkspaceRegistry};
use localforge_mcp::{McpServer, ToolHandler};

pub use worktree::{WorktreeInfo, create_managed_worktree, remove_managed_worktree};

/// High-level instructions provided to cloud MCP clients during `initialize`.
pub const SERVER_INSTRUCTIONS: &str = "\
You are connected to LocalForge, a secure bridge to the user's local development machine.
Start by calling `list_repos` to discover available repositories and their permission tiers \
(`read-only`, `dev`, or `full`).
Prefer `file_outline`, `search_code`, and line-ranged `read_file` before editing to save context; \
use `edit_file` or `multi_edit` for surgical changes; use `get_diagnostics` and `run_tests` to \
verify modifications; use `git_worktree_create` when isolating multi-file experiments; and check \
`git_status` / `git_diff` before committing or opening pull requests.";

/// Registers all 34 built-in `LocalForge` tools, resources, and prompts into a ready-to-serve [`McpServer`].
pub fn build_mcp_server(
    registry: WorkspaceRegistry,
    audit: AuditLog,
    approvals: Option<ApprovalBroker>,
) -> McpServer {
    build_mcp_server_with_reverts(registry, audit, approvals, RevertStore::default())
}

/// Registers all 34 built-in `LocalForge` tools with an explicit shared [`RevertStore`]
/// so Desktop, TUI, and Web Dashboard can trigger 1-click Undo / Revert on file mutations.
pub fn build_mcp_server_with_reverts(
    registry: WorkspaceRegistry,
    audit: AuditLog,
    approvals: Option<ApprovalBroker>,
    reverts: RevertStore,
) -> McpServer {
    let mut handlers: Vec<Arc<dyn ToolHandler>> = Vec::new();
    handlers.extend(fs::tools(registry.clone(), reverts));
    handlers.extend(intel::tools(registry.clone()));
    handlers.extend(testing::tools(registry.clone()));
    handlers.extend(git::tools(registry.clone()));
    handlers.extend(worktree::tools(registry.clone()));
    handlers.extend(github::tools(registry.clone()));

    let resource_handler = Arc::new(resources::LocalForgeResources::new(registry.clone()));
    let prompt_handler = Arc::new(prompts::LocalForgePrompts);

    let server = McpServer::new(
        "localforge",
        env!("CARGO_PKG_VERSION"),
        SERVER_INSTRUCTIONS,
        handlers,
        Some(resource_handler),
        Some(prompt_handler),
        audit,
    );

    if let Some(broker) = approvals {
        server.with_approval_broker(registry, broker)
    } else {
        server.with_registry(registry)
    }
}
