//! Core domain types, configuration persistence, strict path sandboxing,
//! permission policy evaluation, interactive approvals, 1-click revert snapshots,
//! and live audit logging for `LocalForge`.
//!
//! All other crates in the workspace build on top of these primitives so that
//! repository boundaries, permission tiers, and audit trails are enforced
//! consistently across both HTTP/OAuth and stdio transports.

#![forbid(unsafe_code)]

pub mod approval;
pub mod audit;
pub mod config;
pub mod error;
pub mod registry;
pub mod revert;
pub mod sandbox;

pub use approval::{
    ApprovalBroker, ApprovalDecision, ApprovalEvent, ApprovalOutcome, PendingApproval,
    SessionApprovalGrant,
};
pub use audit::{AuditEvent, AuditLog, AuditOutcome};
pub use config::{
    Capability, CommandPolicy, Config, PermissionTier, RepositoryConfig, ServerConfig,
    TunnelConfig, TunnelKind,
};
pub use error::{CoreError, CoreResult};
pub use registry::WorkspaceRegistry;
pub use revert::{RevertStore, RevertSummary};
pub use sandbox::{SandboxedPath, WorkspaceSandbox};
