//! High-capability MCP tool, resource, and prompt implementations for `LocalForge`.
//!
//! Every tool enforces:
//! - Strict repository registration & enabled checks via [`WorkspaceRegistry`]
//! - Per-repository [`localforge_core::PermissionTier`] capability guards
//! - Canonical path sandboxing via [`localforge_core::WorkspaceSandbox`]
//! - Direct argument-vector subprocess execution (never invoking a shell)
//! - Execution timeouts and bounded output sizes

#![forbid(unsafe_code)]

pub mod exec;
pub mod fs;
pub mod git;
pub mod github;
pub mod prompts;
pub mod resources;
pub mod testing;

use std::sync::Arc;

use localforge_core::{ApprovalBroker, AuditLog, WorkspaceRegistry};
use localforge_mcp::{McpServer, ToolHandler};

/// High-level instructions provided to cloud MCP clients during `initialize`.
pub const SERVER_INSTRUCTIONS: &str = "\
You are connected to LocalForge, a secure bridge to the user's local development machine.
Start by calling `list_repos` to discover available repositories and their permission tiers \
(`read-only`, `dev`, or `full`).
Prefer `search_code` and `read_file` (with line ranges) before editing, use `edit_file` for \
surgical changes, run `run_tests` to verify modifications, and check `git_status` / `git_diff` \
before committing or opening pull requests.";

/// Registers all built-in `LocalForge` tools, resources, and prompts into a ready-to-serve [`McpServer`].
pub fn build_mcp_server(
    registry: WorkspaceRegistry,
    audit: AuditLog,
    approvals: Option<ApprovalBroker>,
) -> McpServer {
    let mut handlers: Vec<Arc<dyn ToolHandler>> = Vec::new();
    handlers.extend(fs::tools(registry.clone()));
    handlers.extend(testing::tools(registry.clone()));
    handlers.extend(git::tools(registry.clone()));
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
