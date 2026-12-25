//! Thread-safe runtime registry for managing repositories and evaluating policy.

use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};

use crate::config::{
    Capability, CommandPolicy, Config, PermissionTier, RepositoryConfig, ServerConfig, TunnelConfig,
};
use crate::error::{CoreError, CoreResult};
use crate::sandbox::WorkspaceSandbox;

/// Shared, dynamically updatable repository registry backed by `config.toml`.
///
/// Both the MCP tool runtime and the local Web Dashboard share an instance of
/// `WorkspaceRegistry`, so toggling a repository or changing its permission
/// tier in the dashboard takes effect immediately for connected cloud agents.
#[derive(Debug, Clone)]
pub struct WorkspaceRegistry {
    config: Arc<RwLock<Config>>,
    config_path: Option<PathBuf>,
}

impl WorkspaceRegistry {
    /// Creates a registry backed by an on-disk `config_path`.
    pub fn new(config: Config, config_path: Option<PathBuf>) -> Self {
        Self {
            config: Arc::new(RwLock::new(config)),
            config_path,
        }
    }

    /// Returns a cloned snapshot of the current [`Config`].
    pub fn config_snapshot(&self) -> Config {
        self.config
            .read()
            .map(|guard| guard.clone())
            .unwrap_or_default()
    }

    /// Returns the current [`CommandPolicy`].
    pub fn command_policy(&self) -> CommandPolicy {
        self.config
            .read()
            .map(|guard| guard.commands.clone())
            .unwrap_or_default()
    }

    /// Lists all registered repositories.
    pub fn list_repos(&self) -> Vec<RepositoryConfig> {
        self.config
            .read()
            .map(|guard| guard.repositories.clone())
            .unwrap_or_default()
    }

    /// Lists only currently enabled repositories.
    pub fn list_enabled_repos(&self) -> Vec<RepositoryConfig> {
        self.list_repos()
            .into_iter()
            .filter(|repo| repo.enabled)
            .collect()
    }

    /// Looks up a repository by alias, verifies it is enabled, checks that its
    /// configured [`PermissionTier`] grants `capability`, and returns its
    /// [`RepositoryConfig`] together with a verified [`WorkspaceSandbox`].
    ///
    /// # Errors
    ///
    /// Returns [`CoreError::RepoNotFound`], [`CoreError::RepoDisabled`],
    /// [`CoreError::PermissionDenied`], or [`CoreError::InvalidRepoPath`].
    pub fn authorize(
        &self,
        repo_name: &str,
        capability: Capability,
    ) -> CoreResult<(RepositoryConfig, WorkspaceSandbox)> {
        let repo = self
            .list_repos()
            .into_iter()
            .find(|r| r.name == repo_name)
            .ok_or_else(|| CoreError::RepoNotFound(repo_name.to_owned()))?;

        if !repo.enabled {
            return Err(CoreError::RepoDisabled(repo.name));
        }

        if !repo.tier.allows(capability) {
            return Err(CoreError::PermissionDenied {
                repo: repo.name,
                capability,
                tier: repo.tier,
            });
        }

        let sandbox = WorkspaceSandbox::new(&repo.path, repo.protect_env_files)?;
        Ok((repo, sandbox))
    }

    /// Registers a new local repository and persists the updated configuration.
    ///
    /// # Errors
    ///
    /// Returns [`CoreError::InvalidRepoName`], [`CoreError::InvalidRepoPath`],
    /// [`CoreError::RepoAlreadyExists`], or a persistence error.
    pub fn add_repo(
        &self,
        name: String,
        path: PathBuf,
        tier: PermissionTier,
        description: Option<String>,
    ) -> CoreResult<RepositoryConfig> {
        validate_repo_name(&name)?;
        if !path.is_dir() {
            return Err(CoreError::InvalidRepoPath(path));
        }
        let canonical =
            std::fs::canonicalize(&path).map_err(|source| CoreError::Io { path, source })?;

        let entry = RepositoryConfig {
            name: name.clone(),
            path: canonical,
            tier,
            enabled: true,
            description,
            protect_env_files: true,
            require_approval: false,
        };

        let snapshot = {
            let mut guard = self
                .config
                .write()
                .map_err(|_| CoreError::RepoNotFound("registry lock poisoned".to_owned()))?;
            if guard.repositories.iter().any(|r| r.name == name) {
                return Err(CoreError::RepoAlreadyExists(name));
            }
            guard.repositories.push(entry.clone());
            guard.clone()
        };

        self.persist(&snapshot)?;
        Ok(entry)
    }

    /// Removes a registered repository by alias and persists the change.
    ///
    /// # Errors
    ///
    /// Returns [`CoreError::RepoNotFound`] if the alias does not exist.
    pub fn remove_repo(&self, name: &str) -> CoreResult<()> {
        let snapshot = {
            let mut guard = self
                .config
                .write()
                .map_err(|_| CoreError::RepoNotFound("registry lock poisoned".to_owned()))?;
            let before = guard.repositories.len();
            guard.repositories.retain(|r| r.name != name);
            if guard.repositories.len() == before {
                return Err(CoreError::RepoNotFound(name.to_owned()));
            }
            guard.clone()
        };

        self.persist(&snapshot)?;
        Ok(())
    }

    /// Updates a repository's enabled state, permission tier, and safety toggles.
    ///
    /// # Errors
    ///
    /// Returns [`CoreError::RepoNotFound`] if the alias does not exist.
    pub fn update_repo(
        &self,
        name: &str,
        enabled: Option<bool>,
        tier: Option<PermissionTier>,
        protect_env_files: Option<bool>,
        require_approval: Option<bool>,
    ) -> CoreResult<RepositoryConfig> {
        let (updated, snapshot) = {
            let mut guard = self
                .config
                .write()
                .map_err(|_| CoreError::RepoNotFound("registry lock poisoned".to_owned()))?;
            let repo = guard
                .repositories
                .iter_mut()
                .find(|r| r.name == name)
                .ok_or_else(|| CoreError::RepoNotFound(name.to_owned()))?;

            if let Some(flag) = enabled {
                repo.enabled = flag;
            }
            if let Some(new_tier) = tier {
                repo.tier = new_tier;
            }
            if let Some(protect) = protect_env_files {
                repo.protect_env_files = protect;
            }
            if let Some(approval) = require_approval {
                repo.require_approval = approval;
            }
            let updated = repo.clone();
            (updated, guard.clone())
        };

        self.persist(&snapshot)?;
        Ok(updated)
    }

    /// Persists a new Bearer token into the configuration file.
    ///
    /// # Errors
    ///
    /// Returns a persistence error if saving to disk fails.
    pub fn set_bearer_token(&self, token: String) -> CoreResult<()> {
        let snapshot = {
            let mut guard = self
                .config
                .write()
                .map_err(|_| CoreError::RepoNotFound("registry lock poisoned".to_owned()))?;
            guard.bearer_token = Some(token);
            guard.clone()
        };
        self.persist(&snapshot)
    }

    /// Replaces the in-memory server, tunnel, and command policy settings and persists them.
    ///
    /// # Errors
    ///
    /// Returns a persistence error if saving to disk fails.
    pub fn replace_settings(
        &self,
        server: ServerConfig,
        tunnel: TunnelConfig,
        commands: CommandPolicy,
    ) -> CoreResult<()> {
        let snapshot = {
            let mut guard = self
                .config
                .write()
                .map_err(|_| CoreError::RepoNotFound("registry lock poisoned".to_owned()))?;
            guard.server = server;
            guard.tunnel = tunnel;
            guard.commands = commands;
            guard.clone()
        };
        self.persist(&snapshot)
    }

    /// Returns the config file path if this registry is disk-backed.
    pub fn config_path(&self) -> Option<&Path> {
        self.config_path.as_deref()
    }

    fn persist(&self, config: &Config) -> CoreResult<()> {
        if let Some(path) = &self.config_path {
            config.save(path)?;
        }
        Ok(())
    }
}

/// Validates that a repository alias contains only safe identifier characters.
///
/// # Errors
///
/// Returns [`CoreError::InvalidRepoName`] if empty or containing disallowed characters.
pub fn validate_repo_name(name: &str) -> CoreResult<()> {
    let valid = !name.is_empty()
        && name.len() <= 64
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
        && !name.starts_with('.');

    if valid {
        Ok(())
    } else {
        Err(CoreError::InvalidRepoName(name.to_owned()))
    }
}
