//! Persistent configuration, permission tiers, and command safety policies.

use std::fmt;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::error::{CoreError, CoreResult};

/// Default port for the MCP Streamable HTTP & OAuth endpoint.
pub const DEFAULT_MCP_PORT: u16 = 7878;

/// Default port for the localhost-only administration web dashboard.
pub const DEFAULT_DASHBOARD_PORT: u16 = 7879;

/// Top-level persistent configuration for `LocalForge`.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct Config {
    /// HTTP server binding configuration.
    #[serde(default)]
    pub server: ServerConfig,

    /// Tunnel provider configuration for exposing the MCP server over HTTPS.
    #[serde(default)]
    pub tunnel: TunnelConfig,

    /// Persistent Bearer token for direct token-based MCP clients (optional; auto-generated on init).
    #[serde(default)]
    pub bearer_token: Option<String>,

    /// Default command execution safety limits.
    #[serde(default)]
    pub commands: CommandPolicy,

    /// Registered local repositories exposed to MCP agents.
    #[serde(default)]
    pub repositories: Vec<RepositoryConfig>,
}

impl Config {
    /// Returns the default OS-appropriate configuration file path.
    ///
    /// Respects the `LOCALFORGE_CONFIG` environment variable if set; otherwise
    /// uses `<config_dir>/localforge/config.toml`.
    pub fn default_path() -> PathBuf {
        if let Ok(override_path) = std::env::var("LOCALFORGE_CONFIG")
            && !override_path.trim().is_empty()
        {
            return PathBuf::from(override_path);
        }

        dirs::config_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join("localforge")
            .join("config.toml")
    }

    /// Loads configuration from `path`, returning [`Config::default`] if the
    /// file does not exist yet.
    ///
    /// # Errors
    ///
    /// Returns [`CoreError::Io`] if the file exists but cannot be read, or
    /// [`CoreError::ConfigParse`] if the TOML syntax is invalid.
    pub fn load(path: &Path) -> CoreResult<Self> {
        if !path.exists() {
            return Ok(Self::default());
        }

        let raw = std::fs::read_to_string(path).map_err(|source| CoreError::Io {
            path: path.to_path_buf(),
            source,
        })?;
        let parsed: Self = toml::from_str(&raw)?;
        Ok(parsed)
    }

    /// Persists this configuration atomically to `path`, creating parent
    /// directories as needed and restricting Unix permissions to `0o600`.
    ///
    /// # Errors
    ///
    /// Returns [`CoreError::ConfigSerialize`] or [`CoreError::Io`] on failure.
    pub fn save(&self, path: &Path) -> CoreResult<()> {
        use std::io::Write;

        let parent = path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        std::fs::create_dir_all(parent).map_err(|source| CoreError::Io {
            path: parent.to_path_buf(),
            source,
        })?;

        let serialized = toml::to_string_pretty(self)?;
        let file_name = path.file_name().map_or_else(
            || "config.toml".to_owned(),
            |n| n.to_string_lossy().into_owned(),
        );
        let tmp_path = parent.join(format!(".{file_name}.tmp.{}", uuid::Uuid::new_v4()));

        let write_result = (|| -> std::io::Result<()> {
            let mut opts = std::fs::OpenOptions::new();
            opts.write(true).create_new(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt;
                opts.mode(0o600);
            }
            let mut file = opts.open(&tmp_path)?;
            file.write_all(serialized.as_bytes())?;
            file.sync_all()?;
            Ok(())
        })();

        if let Err(source) = write_result {
            let _ = std::fs::remove_file(&tmp_path);
            return Err(CoreError::Io {
                path: tmp_path,
                source,
            });
        }

        if let Err(source) = std::fs::rename(&tmp_path, path) {
            let _ = std::fs::remove_file(&tmp_path);
            return Err(CoreError::Io {
                path: path.to_path_buf(),
                source,
            });
        }
        Ok(())
    }
}

/// Network binding configuration for the MCP server and local Web Dashboard.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ServerConfig {
    /// Host address for the MCP endpoint (defaults to `127.0.0.1` so only the
    /// local machine or tunnel daemon can reach it directly).
    #[serde(default = "default_host")]
    pub mcp_host: String,

    /// Port for the MCP Streamable HTTP & OAuth 2.1 endpoint.
    #[serde(default = "default_mcp_port")]
    pub mcp_port: u16,

    /// Port for the local-only Web Dashboard (`127.0.0.1` always enforced).
    #[serde(default = "default_dashboard_port")]
    pub dashboard_port: u16,

    /// Whether the local Web Dashboard is enabled when running `localforge up`.
    #[serde(default = "default_true")]
    pub dashboard_enabled: bool,
}

impl Default for ServerConfig {
    fn default() -> Self {
        Self {
            mcp_host: default_host(),
            mcp_port: default_mcp_port(),
            dashboard_port: default_dashboard_port(),
            dashboard_enabled: true,
        }
    }
}

/// Supported HTTPS tunneling backends for exposing `LocalForge` to cloud agents.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "kebab-case")]
pub enum TunnelKind {
    /// Zero-account ephemeral Cloudflare Quick Tunnel (`*.trycloudflare.com`).
    #[default]
    CloudflareQuick,
    /// Permanent Cloudflare Named Tunnel using a tunnel token or tunnel name.
    CloudflareNamed,
    /// Permanent Tailscale Funnel URL (`https://<node>.<tailnet>.ts.net`).
    TailscaleFunnel,
    /// No managed tunnel — use local HTTP or a user-managed reverse proxy URL.
    None,
}

impl fmt::Display for TunnelKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::CloudflareQuick => f.write_str("cloudflare-quick"),
            Self::CloudflareNamed => f.write_str("cloudflare-named"),
            Self::TailscaleFunnel => f.write_str("tailscale-funnel"),
            Self::None => f.write_str("none"),
        }
    }
}

/// Configuration for the selected tunnel provider.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
pub struct TunnelConfig {
    /// Which tunnel provider to launch on `localforge up`.
    #[serde(default)]
    pub kind: TunnelKind,

    /// Optional explicit public base URL (required for `CloudflareNamed` when
    /// using a token, or for `None` behind a custom reverse proxy).
    #[serde(default)]
    pub public_url: Option<String>,

    /// Optional Cloudflare Named Tunnel token (can also be supplied via
    /// `CLOUDFLARE_TUNNEL_TOKEN`).
    #[serde(default)]
    pub cloudflare_token: Option<String>,

    /// Optional custom binary path for `cloudflared`.
    #[serde(default)]
    pub cloudflared_bin: Option<String>,

    /// Optional custom binary path for `tailscale`.
    #[serde(default)]
    pub tailscale_bin: Option<String>,
}

/// Granular capability checked before executing any tool against a repository.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub enum Capability {
    /// List files and read file contents.
    ReadFiles,
    /// Search code and inspect repository metadata.
    SearchCode,
    /// Create, edit, or delete files inside the repository.
    WriteFiles,
    /// Execute detected test suites and linters.
    RunTests,
    /// Execute arbitrary allowed development commands inside the repository.
    RunCommands,
    /// Run read-only Git inspection commands (`status`, `diff`, `log`, `branch`).
    GitRead,
    /// Run local mutating Git commands (`checkout`, `add`, `commit`, `stash`).
    GitWriteLocal,
    /// Run remote Git commands (`push`, `pull`, `fetch`).
    GitRemote,
    /// Run read-only GitHub queries (`pr list/view/checks`, `issue list/view`, `run list/view`).
    GitHubRead,
    /// Run mutating GitHub operations (`pr create`, `issue create`, comments).
    GitHubWrite,
}

impl fmt::Display for Capability {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let name = match self {
            Self::ReadFiles => "read_files",
            Self::SearchCode => "search_code",
            Self::WriteFiles => "write_files",
            Self::RunTests => "run_tests",
            Self::RunCommands => "run_commands",
            Self::GitRead => "git_read",
            Self::GitWriteLocal => "git_write_local",
            Self::GitRemote => "git_remote",
            Self::GitHubRead => "github_read",
            Self::GitHubWrite => "github_write",
        };
        f.write_str(name)
    }
}

/// High-level permission tier assigned to each registered repository.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "kebab-case")]
pub enum PermissionTier {
    /// Inspect files, search code, read Git history and GitHub PRs/issues. No writes or commands.
    ReadOnly,
    /// Read + edit files, run tests/linters, and perform local Git commits/branches (no push/PR creation).
    #[default]
    Dev,
    /// Full local engineering workflow: edit, test, run allowed commands, push branches, and manage GitHub PRs/issues.
    Full,
}

impl PermissionTier {
    /// Returns `true` if this tier grants the requested [`Capability`].
    pub const fn allows(self, capability: Capability) -> bool {
        match self {
            Self::ReadOnly => matches!(
                capability,
                Capability::ReadFiles
                    | Capability::SearchCode
                    | Capability::GitRead
                    | Capability::GitHubRead
            ),
            Self::Dev => matches!(
                capability,
                Capability::ReadFiles
                    | Capability::SearchCode
                    | Capability::WriteFiles
                    | Capability::RunTests
                    | Capability::GitRead
                    | Capability::GitWriteLocal
                    | Capability::GitHubRead
            ),
            Self::Full => true,
        }
    }
}

impl fmt::Display for PermissionTier {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ReadOnly => f.write_str("read-only"),
            Self::Dev => f.write_str("dev"),
            Self::Full => f.write_str("full"),
        }
    }
}

/// Safety limits and allowlists for subprocess execution.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CommandPolicy {
    /// Maximum runtime in seconds before a test or command subprocess is killed.
    #[serde(default = "default_timeout_secs")]
    pub timeout_secs: u64,

    /// Maximum stdout/stderr bytes captured per command to keep responses bounded.
    #[serde(default = "default_max_output_bytes")]
    pub max_output_bytes: usize,

    /// Executable names allowed for the `run_command` tool in `Full` tier.
    #[serde(default = "default_allowed_executables")]
    pub allowed_executables: Vec<String>,
}

impl Default for CommandPolicy {
    fn default() -> Self {
        Self {
            timeout_secs: default_timeout_secs(),
            max_output_bytes: default_max_output_bytes(),
            allowed_executables: default_allowed_executables(),
        }
    }
}

/// Configuration for a single registered local repository.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct RepositoryConfig {
    /// Short, URL-safe alias used by agents to address this repository.
    pub name: String,

    /// Local filesystem path to the repository root.
    pub path: PathBuf,

    /// Permission tier controlling which capabilities agents may invoke.
    #[serde(default)]
    pub tier: PermissionTier,

    /// Whether this repository is currently active and visible to agents.
    #[serde(default = "default_true")]
    pub enabled: bool,

    /// Optional human-readable description shown to agents during discovery.
    #[serde(default)]
    pub description: Option<String>,

    /// Whether hidden `.env*` files are protected from reads and writes.
    #[serde(default = "default_true")]
    pub protect_env_files: bool,

    /// Whether mutating or high-privilege tool calls require live user approval in the Web Dashboard.
    #[serde(default)]
    pub require_approval: bool,
}

fn default_host() -> String {
    "127.0.0.1".to_owned()
}

const fn default_mcp_port() -> u16 {
    DEFAULT_MCP_PORT
}

const fn default_dashboard_port() -> u16 {
    DEFAULT_DASHBOARD_PORT
}

const fn default_true() -> bool {
    true
}

const fn default_timeout_secs() -> u64 {
    120
}

const fn default_max_output_bytes() -> usize {
    128 * 1024
}

fn default_allowed_executables() -> Vec<String> {
    [
        "cargo", "rustc", "rustfmt", "npm", "npx", "pnpm", "yarn", "bun", "node", "deno", "python",
        "python3", "pytest", "uv", "poetry", "ruff", "mypy", "go", "dotnet", "mvn", "gradle",
        "make", "just", "cmake", "ctest", "zig", "mix", "bundle", "rspec",
    ]
    .into_iter()
    .map(str::to_owned)
    .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn permission_tier_matrix_enforces_least_privilege() {
        assert!(PermissionTier::ReadOnly.allows(Capability::ReadFiles));
        assert!(PermissionTier::ReadOnly.allows(Capability::GitRead));
        assert!(!PermissionTier::ReadOnly.allows(Capability::WriteFiles));
        assert!(!PermissionTier::ReadOnly.allows(Capability::RunTests));

        assert!(PermissionTier::Dev.allows(Capability::WriteFiles));
        assert!(PermissionTier::Dev.allows(Capability::RunTests));
        assert!(PermissionTier::Dev.allows(Capability::GitWriteLocal));
        assert!(!PermissionTier::Dev.allows(Capability::GitRemote));
        assert!(!PermissionTier::Dev.allows(Capability::GitHubWrite));

        assert!(PermissionTier::Full.allows(Capability::GitRemote));
        assert!(PermissionTier::Full.allows(Capability::GitHubWrite));
        assert!(PermissionTier::Full.allows(Capability::RunCommands));
    }

    #[test]
    fn config_roundtrip_toml() {
        let dir = tempfile::tempdir().ok();
        assert!(dir.is_some());
        if let Some(dir) = dir {
            let path = dir.path().join("nested").join("config.toml");
            let mut cfg = Config::default();
            cfg.repositories.push(RepositoryConfig {
                name: "demo".to_owned(),
                path: dir.path().to_path_buf(),
                tier: PermissionTier::Dev,
                enabled: true,
                description: Some("Demo repo".to_owned()),
                protect_env_files: true,
                require_approval: false,
            });
            assert!(cfg.save(&path).is_ok());
            let loaded = Config::load(&path);
            assert!(loaded.is_ok());
            if let Ok(loaded) = loaded {
                assert_eq!(loaded, cfg);
            }
        }
    }
}
