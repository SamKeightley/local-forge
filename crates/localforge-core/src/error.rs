//! Structured error types for `localforge-core`.

use std::path::PathBuf;

use thiserror::Error;

use crate::config::{Capability, PermissionTier};

/// Convenience result alias using [`CoreError`].
pub type CoreResult<T> = Result<T, CoreError>;

/// Errors produced by core configuration, sandboxing, and policy operations.
#[derive(Debug, Error)]
pub enum CoreError {
    /// Failed to read or write a file on disk.
    #[error("I/O error at {path}: {source}")]
    Io {
        /// Path associated with the I/O operation.
        path: PathBuf,
        /// Underlying OS error.
        #[source]
        source: std::io::Error,
    },

    /// Failed to parse the TOML configuration file.
    #[error("failed to parse configuration: {0}")]
    ConfigParse(#[from] toml::de::Error),

    /// Failed to serialize the TOML configuration file.
    #[error("failed to serialize configuration: {0}")]
    ConfigSerialize(#[from] toml::ser::Error),

    /// The requested repository alias was not found in the registry.
    #[error("repository '{0}' is not registered")]
    RepoNotFound(String),

    /// A repository with the same alias is already registered.
    #[error("repository '{0}' is already registered")]
    RepoAlreadyExists(String),

    /// The repository is registered but currently disabled by the user.
    #[error("repository '{0}' is currently disabled")]
    RepoDisabled(String),

    /// A repository root path does not exist or is not a directory.
    #[error("repository path '{0}' does not exist or is not a directory")]
    InvalidRepoPath(PathBuf),

    /// A requested path attempted to escape its sandboxed repository root.
    #[error("path '{requested}' escapes repository root '{root}'")]
    PathEscape {
        /// The raw path requested by the caller.
        requested: String,
        /// The canonical root of the repository.
        root: PathBuf,
    },

    /// Access to a sensitive path pattern is denied by policy.
    #[error("access to protected path '{0}' is denied by policy")]
    ProtectedPath(String),

    /// The repository's permission tier does not allow the requested capability.
    #[error(
        "capability '{capability}' is not permitted for repository '{repo}' (current tier: {tier})"
    )]
    PermissionDenied {
        /// Repository alias.
        repo: String,
        /// Required capability.
        capability: Capability,
        /// Current configured permission tier.
        tier: PermissionTier,
    },

    /// A repository name failed validation.
    #[error(
        "invalid repository name '{0}': must be non-empty ASCII alphanumeric, '-', '_', or '.'"
    )]
    InvalidRepoName(String),
}
