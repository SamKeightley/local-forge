//! `localforge` — Connect cloud AI agents seamlessly to local repositories, tests,
//! Git workflows, and GitHub commands over Model Context Protocol (MCP).

#![forbid(unsafe_code)]

use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::{Parser, Subcommand, ValueEnum};
use localforge_auth::{AuthStore, generate_bearer_token};
use localforge_core::{
    ApprovalBroker, AuditLog, Config, PermissionTier, TunnelConfig, TunnelKind, WorkspaceRegistry,
};
use localforge_mcp::run_stdio;
use localforge_server::{AppState, build_dashboard_router, build_mcp_router};
use localforge_tools::build_mcp_server;
use localforge_tunnel::start_tunnel;
use tokio::net::TcpListener;
use tracing::{error, info, warn};
use tracing_subscriber::EnvFilter;

/// Seamless, secure MCP bridge giving cloud AI agents access to your local
/// repositories, test runners, Git workflows, and GitHub CLI.
#[derive(Debug, Parser)]
#[command(name = "localforge", version, about, long_about = None)]
struct Cli {
    /// Override the default configuration file path (`config.toml`).
    #[arg(long, global = true, env = "LOCALFORGE_CONFIG")]
    config: Option<PathBuf>,

    /// Subcommand to execute.
    #[command(subcommand)]
    command: Commands,
}

#[derive(Debug, Subcommand)]
enum Commands {
    /// Initialize `LocalForge` configuration and generate an access token.
    Init {
        /// Also register the current working directory as a repository.
        #[arg(long)]
        add_cwd: bool,

        /// Permission tier to assign if `--add-cwd` is passed.
        #[arg(long, value_enum, default_value_t = TierArg::Dev)]
        tier: TierArg,
    },

    /// Register a local repository so agents can access it.
    Add {
        /// Path to the local repository directory.
        path: PathBuf,

        /// Short alias used by agents (defaults to the directory name).
        #[arg(short, long)]
        name: Option<String>,

        /// Permission tier controlling allowed agent capabilities.
        #[arg(short, long, value_enum, default_value_t = TierArg::Dev)]
        tier: TierArg,

        /// Optional description shown to agents during discovery.
        #[arg(short, long)]
        description: Option<String>,
    },

    /// Unregister a repository by alias.
    Remove {
        /// Repository alias to remove.
        name: String,
    },

    /// List all registered repositories and their permission tiers.
    Repos,

    /// Start the MCP server, local Web Dashboard, and optional HTTPS tunnel.
    Up {
        /// Tunnel provider to expose the MCP endpoint over HTTPS.
        #[arg(long, value_enum)]
        tunnel: Option<TunnelArg>,

        /// Local port for the MCP Streamable HTTP & OAuth 2.1 endpoint.
        #[arg(long)]
        port: Option<u16>,

        /// Localhost-only port for the Web Dashboard UI.
        #[arg(long)]
        dashboard_port: Option<u16>,

        /// Disable the local Web Dashboard UI.
        #[arg(long)]
        no_dashboard: bool,

        /// Explicit public base URL (for named tunnels or custom reverse proxies).
        #[arg(long)]
        public_url: Option<String>,

        /// Print the full Bearer token in the startup banner.
        #[arg(long)]
        show_token: bool,
    },

    /// Launch the interactive 60-FPS Rust TUI with an embedded background bridge.
    Tui,

    /// Run `LocalForge` as a local stdio MCP server (for desktop/IDE agents).
    Stdio,

    /// Display or rotate the persistent Bearer access token.
    Token {
        /// Generate and save a brand new Bearer token (invalidates the old one).
        #[arg(long)]
        rotate: bool,
    },

    /// Check local toolchain health (`git`, `gh`, `cloudflared`, `tailscale`) and repos.
    Doctor,
}

#[derive(Debug, Clone, Copy, ValueEnum)]
enum TierArg {
    ReadOnly,
    Dev,
    Full,
}

impl From<TierArg> for PermissionTier {
    fn from(value: TierArg) -> Self {
        match value {
            TierArg::ReadOnly => Self::ReadOnly,
            TierArg::Dev => Self::Dev,
            TierArg::Full => Self::Full,
        }
    }
}

#[derive(Debug, Clone, Copy, ValueEnum)]
enum TunnelArg {
    CloudflareQuick,
    CloudflareNamed,
    TailscaleFunnel,
    None,
}

impl From<TunnelArg> for TunnelKind {
    fn from(value: TunnelArg) -> Self {
        match value {
            TunnelArg::CloudflareQuick => Self::CloudflareQuick,
            TunnelArg::CloudflareNamed => Self::CloudflareNamed,
            TunnelArg::TailscaleFunnel => Self::TailscaleFunnel,
            TunnelArg::None => Self::None,
        }
    }
}

#[tokio::main]
async fn main() -> ExitCode {
    let cli = Cli::parse();

    let is_quiet_stdout = matches!(cli.command, Commands::Stdio | Commands::Tui);
    init_tracing(is_quiet_stdout);

    let config_path = cli.config.unwrap_or_else(Config::default_path);

    let outcome = match cli.command {
        Commands::Init { add_cwd, tier } => cmd_init(&config_path, add_cwd, tier.into()),
        Commands::Add {
            path,
            name,
            tier,
            description,
        } => cmd_add(&config_path, path, name, tier.into(), description),
        Commands::Remove { name } => cmd_remove(&config_path, &name),
        Commands::Repos => cmd_repos(&config_path),
        Commands::Up {
            tunnel,
            port,
            dashboard_port,
            no_dashboard,
            public_url,
            show_token,
        } => {
            cmd_up(
                &config_path,
                tunnel.map(Into::into),
                port,
                dashboard_port,
                no_dashboard,
                public_url,
                show_token,
            )
            .await
        }
        Commands::Tui => localforge_tui::run_tui(config_path).await,
        Commands::Stdio => cmd_stdio(&config_path).await,
        Commands::Token { rotate } => cmd_token(&config_path, rotate),
        Commands::Doctor => cmd_doctor(&config_path).await,
    };

    match outcome {
        Ok(()) => ExitCode::SUCCESS,
        Err(msg) => {
            eprintln!("error: {msg}");
            ExitCode::FAILURE
        }
    }
}

fn init_tracing(to_stderr: bool) {
    let filter = EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| EnvFilter::new("localforge=info,warn"));
    let builder = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_target(false);

    if to_stderr {
        builder.with_writer(std::io::stderr).init();
    } else {
        builder.init();
    }
}

fn ensure_config_with_token(config_path: &Path) -> Result<(Config, bool), String> {
    let mut cfg = Config::load(config_path).map_err(|e| e.to_string())?;
    let created_token = if cfg
        .bearer_token
        .as_deref()
        .is_none_or(|t| t.trim().is_empty())
    {
        cfg.bearer_token = Some(generate_bearer_token());
        cfg.save(config_path).map_err(|e| e.to_string())?;
        true
    } else {
        false
    };
    Ok((cfg, created_token))
}

fn cmd_init(config_path: &Path, add_cwd: bool, tier: PermissionTier) -> Result<(), String> {
    let (cfg, created_token) = ensure_config_with_token(config_path)?;
    let registry = WorkspaceRegistry::new(cfg, Some(config_path.to_path_buf()));

    println!(
        "LocalForge configuration ready at: {}",
        config_path.display()
    );
    if created_token {
        println!("Generated a new high-entropy Bearer access token.");
    }

    if add_cwd {
        let cwd = std::env::current_dir().map_err(|e| e.to_string())?;
        let alias = derive_repo_alias(&cwd);
        let entry = registry
            .add_repo(alias, cwd, tier, None)
            .map_err(|e| e.to_string())?;
        println!(
            "Registered repository '{}' ({}) [tier: {}]",
            entry.name,
            entry.path.display(),
            entry.tier
        );
    }

    println!("\nNext steps:");
    if add_cwd {
        println!("  1. Start bridge: localforge up");
    } else {
        println!("  1. Add a repo:   localforge add . --tier dev");
        println!("  2. Start bridge: localforge up");
    }
    Ok(())
}

fn cmd_add(
    config_path: &Path,
    path: PathBuf,
    name: Option<String>,
    tier: PermissionTier,
    description: Option<String>,
) -> Result<(), String> {
    let (cfg, _) = ensure_config_with_token(config_path)?;
    let registry = WorkspaceRegistry::new(cfg, Some(config_path.to_path_buf()));
    let resolved = if path.is_relative() {
        std::env::current_dir()
            .map_err(|e| e.to_string())?
            .join(&path)
    } else {
        path
    };
    let alias = name.unwrap_or_else(|| derive_repo_alias(&resolved));
    let entry = registry
        .add_repo(alias, resolved, tier, description)
        .map_err(|e| e.to_string())?;

    println!(
        "Added repository '{}' -> {} (tier: {})",
        entry.name,
        entry.path.display(),
        entry.tier
    );
    Ok(())
}

fn cmd_remove(config_path: &Path, name: &str) -> Result<(), String> {
    let cfg = Config::load(config_path).map_err(|e| e.to_string())?;
    let registry = WorkspaceRegistry::new(cfg, Some(config_path.to_path_buf()));
    registry.remove_repo(name).map_err(|e| e.to_string())?;
    println!("Removed repository '{name}'.");
    Ok(())
}

fn cmd_repos(config_path: &Path) -> Result<(), String> {
    let cfg = Config::load(config_path).map_err(|e| e.to_string())?;
    if cfg.repositories.is_empty() {
        println!("No repositories registered yet. Run `localforge add <path>` to register one.");
        return Ok(());
    }

    println!("{:<20} {:<10} {:<9} PATH", "ALIAS", "TIER", "ENABLED");
    println!("{}", "-".repeat(72));
    for repo in &cfg.repositories {
        println!(
            "{:<20} {:<10} {:<9} {}",
            repo.name,
            repo.tier,
            if repo.enabled { "yes" } else { "no" },
            repo.path.display()
        );
    }
    Ok(())
}

fn cmd_token(config_path: &Path, rotate: bool) -> Result<(), String> {
    let (mut cfg, _) = ensure_config_with_token(config_path)?;
    if rotate {
        let next = generate_bearer_token();
        cfg.bearer_token = Some(next.clone());
        cfg.save(config_path).map_err(|e| e.to_string())?;
        println!("Rotated Bearer token:\n{next}");
    } else if let Some(tok) = cfg.bearer_token {
        println!("{tok}");
    }
    Ok(())
}

async fn cmd_stdio(config_path: &Path) -> Result<(), String> {
    let (cfg, _) = ensure_config_with_token(config_path)?;
    let registry = WorkspaceRegistry::new(cfg, Some(config_path.to_path_buf()));
    let audit = AuditLog::default();
    let server = build_mcp_server(registry, audit, None);
    run_stdio(server).await.map_err(|e| e.to_string())
}

#[allow(clippy::too_many_arguments)]
async fn cmd_up(
    config_path: &Path,
    tunnel_override: Option<TunnelKind>,
    port_override: Option<u16>,
    dashboard_port_override: Option<u16>,
    no_dashboard: bool,
    public_url_override: Option<String>,
    show_token: bool,
) -> Result<(), String> {
    let (cfg, _) = ensure_config_with_token(config_path)?;
    let bearer_token = cfg
        .bearer_token
        .clone()
        .unwrap_or_else(generate_bearer_token);

    let mcp_port = port_override.unwrap_or(cfg.server.mcp_port);
    let dashboard_port = dashboard_port_override.unwrap_or(cfg.server.dashboard_port);
    let dashboard_enabled = !no_dashboard && cfg.server.dashboard_enabled;

    let mut tunnel_cfg: TunnelConfig = cfg.tunnel.clone();
    if let Some(kind) = tunnel_override {
        tunnel_cfg.kind = kind;
    }
    if let Some(url) = public_url_override {
        tunnel_cfg.public_url = Some(url);
    }

    let registry = WorkspaceRegistry::new(cfg.clone(), Some(config_path.to_path_buf()));
    let audit = AuditLog::default();
    let approvals = ApprovalBroker::default();
    let auth = AuthStore::new(bearer_token.clone());
    let mcp = build_mcp_server(
        registry.clone(),
        audit.clone(),
        dashboard_enabled.then(|| approvals.clone()),
    );

    let initial_url = format!("http://127.0.0.1:{mcp_port}");
    let state = AppState::new(
        mcp,
        registry.clone(),
        auth.clone(),
        audit,
        approvals,
        &initial_url,
        tunnel_cfg.kind,
    );

    let mcp_addr: SocketAddr = format!("{}:{mcp_port}", cfg.server.mcp_host)
        .parse()
        .map_err(|e| format!("invalid MCP bind address: {e}"))?;
    let mcp_listener = TcpListener::bind(mcp_addr)
        .await
        .map_err(|e| format!("failed to bind MCP port {mcp_addr}: {e}"))?;

    let mcp_router = build_mcp_router(state.clone());
    let mcp_handle = tokio::spawn(async move {
        if let Err(err) = localforge_server::serve(mcp_listener, mcp_router).await {
            error!(error = %err, "MCP HTTP server stopped unexpectedly");
        }
    });

    let dashboard_handle = if dashboard_enabled {
        let dash_addr: SocketAddr = format!("127.0.0.1:{dashboard_port}")
            .parse()
            .map_err(|e| format!("invalid dashboard bind address: {e}"))?;
        let dash_listener = TcpListener::bind(dash_addr)
            .await
            .map_err(|e| format!("failed to bind dashboard port {dash_addr}: {e}"))?;
        let dash_router = build_dashboard_router(state.clone());
        Some(tokio::spawn(async move {
            if let Err(err) = localforge_server::serve(dash_listener, dash_router).await {
                error!(error = %err, "Dashboard HTTP server stopped unexpectedly");
            }
        }))
    } else {
        None
    };

    let active_tunnel = match start_tunnel(&tunnel_cfg, mcp_port).await {
        Ok(t) => {
            state.set_public_url(t.public_url());
            Some(t)
        }
        Err(err) => {
            warn!(error = %err, "Tunnel failed to start; falling back to localhost-only mode");
            eprintln!("warning: {err}");
            eprintln!(
                "Continuing on local HTTP only ({}).",
                state.mcp_endpoint_url()
            );
            None
        }
    };

    print_startup_banner(
        &state,
        dashboard_enabled.then_some(dashboard_port),
        show_token,
    );

    info!("LocalForge is running. Press Ctrl+C to stop.");
    if let Err(err) = tokio::signal::ctrl_c().await {
        warn!(error = %err, "Failed to listen for Ctrl+C");
    }

    println!("\nShutting down LocalForge...");
    if let Some(tunnel) = active_tunnel {
        tunnel.shutdown().await;
    }
    mcp_handle.abort();
    if let Some(handle) = dashboard_handle {
        handle.abort();
    }
    Ok(())
}

fn print_startup_banner(state: &AppState, dashboard_port: Option<u16>, show_token: bool) {
    let token_display = if show_token {
        state.auth.bearer_token()
    } else {
        "(hidden — view in Web Dashboard or run `localforge token`)".to_owned()
    };
    let repos = state.registry.list_enabled_repos();

    println!("\n================================================================");
    println!(
        "  LocalForge v{} — Cloud-to-Local MCP Bridge",
        env!("CARGO_PKG_VERSION")
    );
    println!("================================================================");
    println!("  MCP Endpoint   : {}", state.mcp_endpoint_url());
    println!("  Tunnel Mode    : {}", state.tunnel_kind());
    if let Some(port) = dashboard_port {
        println!("  Web Dashboard  : http://127.0.0.1:{port}  (local-only)");
    }
    println!(
        "  Pairing Code   : {}  (enter on OAuth browser consent)",
        state.auth.pairing_code()
    );
    println!("  Bearer Token   : {token_display}");
    println!("  Active Tools   : {} MCP tools", state.mcp.tool_count());
    println!("  Enabled Repos  : {}", repos.len());
    for repo in &repos {
        println!(
            "    - {} [{}] ({})",
            repo.name,
            repo.tier,
            repo.path.display()
        );
    }
    if repos.is_empty() {
        println!("    (none yet — add repos in the Web Dashboard or run `localforge add <path>`)");
    }
    println!("================================================================\n");
}

async fn cmd_doctor(config_path: &Path) -> Result<(), String> {
    println!("LocalForge Environment Diagnostics\n");
    println!("Config file : {}", config_path.display());

    let checks = [
        ("git", vec!["--version"], "Required for Git tools"),
        (
            "gh",
            vec!["--version"],
            "Required for GitHub PR/Issue/Actions tools",
        ),
        (
            "cloudflared",
            vec!["--version"],
            "Required for zero-account Cloudflare Quick/Named Tunnels",
        ),
        (
            "tailscale",
            vec!["version"],
            "Optional for permanent Tailscale Funnel URLs",
        ),
    ];

    for (bin, args, purpose) in checks {
        let output = tokio::process::Command::new(bin).args(&args).output().await;
        match output {
            Ok(out) if out.status.success() => {
                let first_line = String::from_utf8_lossy(&out.stdout)
                    .lines()
                    .next()
                    .unwrap_or("installed")
                    .trim()
                    .to_owned();
                println!("  [OK]      {bin:<12} {first_line}");
            }
            _ => {
                println!("  [MISSING] {bin:<12} {purpose}");
            }
        }
    }

    let gh_auth = tokio::process::Command::new("gh")
        .args(["auth", "status"])
        .output()
        .await;
    match gh_auth {
        Ok(out) if out.status.success() => println!("  [OK]      gh auth      authenticated"),
        Ok(_) => println!("  [WARN]    gh auth      not logged in (run `gh auth login`)"),
        Err(_) => {}
    }

    let cfg = Config::load(config_path).map_err(|e| e.to_string())?;
    println!("\nRegistered repositories ({}):", cfg.repositories.len());
    for repo in &cfg.repositories {
        let exists = repo.path.is_dir();
        let status = if exists { "OK" } else { "MISSING" };
        println!(
            "  [{status:<7}] {} [{}] -> {}",
            repo.name,
            repo.tier,
            repo.path.display()
        );
    }

    Ok(())
}

fn derive_repo_alias(path: &Path) -> String {
    let raw = path
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "repo".to_owned());

    let cleaned: String = raw
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.') {
                c
            } else {
                '-'
            }
        })
        .collect();

    let trimmed = cleaned.trim_start_matches('.');
    if trimmed.is_empty() {
        "repo".to_owned()
    } else {
        trimmed.to_owned()
    }
}
