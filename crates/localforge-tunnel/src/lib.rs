//! Pluggable HTTPS tunneling backends for exposing `LocalForge` to cloud AI agents.
//!
//! Supported providers:
//! - [`TunnelKind::CloudflareQuick`] — Zero-account ephemeral `*.trycloudflare.com` URL via `cloudflared`
//! - [`TunnelKind::CloudflareNamed`] — Permanent custom-domain Cloudflare Tunnel using a tunnel token
//! - [`TunnelKind::TailscaleFunnel`] — Permanent `*.ts.net` HTTPS URL via Tailscale Funnel
//! - [`TunnelKind::None`] — Direct local HTTP or user-managed reverse proxy URL

#![forbid(unsafe_code)]

pub mod provision;

use std::process::Stdio;
use std::time::Duration;

pub use provision::{
    find_existing_cloudflared, install_managed_cloudflared, managed_cloudflared_path,
    resolve_or_install_cloudflared,
};

use localforge_core::{TunnelConfig, TunnelKind};
use regex::Regex;
use thiserror::Error;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::{Child, Command};
use tracing::{debug, info, warn};

/// Convenience result alias for tunnel operations.
pub type TunnelResult<T> = Result<T, TunnelError>;

/// Errors produced when starting or managing a tunnel provider.
#[derive(Debug, Error)]
pub enum TunnelError {
    /// Required tunnel CLI binary (`cloudflared` or `tailscale`) is missing from `PATH`.
    #[error("required binary '{binary}' was not found on PATH. {hint}")]
    BinaryNotFound {
        /// Binary name that could not be located.
        binary: String,
        /// Actionable install guidance for the user.
        hint: String,
    },

    /// Required configuration (such as a tunnel token or public URL) is missing.
    #[error("tunnel configuration error: {0}")]
    InvalidConfig(String),

    /// Failed to spawn or communicate with the tunnel process.
    #[error("failed to launch tunnel process: {0}")]
    ProcessFailed(String),

    /// Timed out waiting for the tunnel daemon to report its public HTTPS URL.
    #[error("timed out waiting for {provider} to publish a public HTTPS URL")]
    StartupTimeout {
        /// Provider name.
        provider: &'static str,
    },
}

/// A live, running tunnel exposing the local MCP port to the internet (or localhost).
#[derive(Debug)]
pub struct ActiveTunnel {
    kind: TunnelKind,
    public_url: String,
    child: Option<Child>,
}

impl ActiveTunnel {
    /// Returns the public base URL (without trailing slash) pointing to the MCP server.
    pub fn public_url(&self) -> &str {
        &self.public_url
    }

    /// Returns the full MCP Streamable HTTP endpoint URL (`<public_url>/mcp`).
    pub fn mcp_endpoint_url(&self) -> String {
        format!("{}/mcp", self.public_url.trim_end_matches('/'))
    }

    /// Returns the active [`TunnelKind`].
    pub const fn kind(&self) -> TunnelKind {
        self.kind
    }

    /// Cleanly shuts down the underlying tunnel subprocess, if any.
    pub async fn shutdown(mut self) {
        if let Some(mut child) = self.child.take() {
            let _ = child.kill().await;
            let _ = child.wait().await;
        }
    }
}

/// Launches the configured tunnel backend targeting `http://127.0.0.1:<local_port>`.
///
/// # Errors
///
/// Returns [`TunnelError`] if the provider binary is missing, misconfigured, or
/// fails to initialize before the startup timeout expires.
pub async fn start_tunnel(config: &TunnelConfig, local_port: u16) -> TunnelResult<ActiveTunnel> {
    match config.kind {
        TunnelKind::CloudflareQuick => start_cloudflare_quick(config, local_port).await,
        TunnelKind::CloudflareNamed => start_cloudflare_named(config).await,
        TunnelKind::TailscaleFunnel => start_tailscale_funnel(config, local_port).await,
        TunnelKind::None => Ok(start_direct(config, local_port)),
    }
}

fn start_direct(config: &TunnelConfig, local_port: u16) -> ActiveTunnel {
    let url = config
        .public_url
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map_or_else(
            || format!("http://127.0.0.1:{local_port}"),
            |s| s.trim_end_matches('/').to_owned(),
        );

    ActiveTunnel {
        kind: TunnelKind::None,
        public_url: url,
        child: None,
    }
}

async fn start_cloudflare_quick(
    config: &TunnelConfig,
    local_port: u16,
) -> TunnelResult<ActiveTunnel> {
    let bin = resolve_or_install_cloudflared(config.cloudflared_bin.as_deref()).await?;

    let target = format!("http://127.0.0.1:{local_port}");
    info!(binary = %bin.display(), target = %target, "Starting Cloudflare Quick Tunnel (zero-account)");

    let mut child = Command::new(&bin)
        .args(["tunnel", "--no-autoupdate", "--url", &target])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .map_err(|err| {
            if err.kind() == std::io::ErrorKind::NotFound {
                TunnelError::BinaryNotFound {
                    binary: bin.display().to_string(),
                    hint: "Install cloudflared or run with `--tunnel none`.".to_owned(),
                }
            } else {
                TunnelError::ProcessFailed(err.to_string())
            }
        })?;

    let stderr = child.stderr.take().ok_or_else(|| {
        TunnelError::ProcessFailed("failed to capture cloudflared stderr".to_owned())
    })?;

    let url_regex = Regex::new(r"https://[a-zA-Z0-9-]+\.trycloudflare\.com")
        .map_err(|e| TunnelError::ProcessFailed(e.to_string()))?;

    let mut lines = BufReader::new(stderr).lines();
    let discovered = tokio::time::timeout(Duration::from_secs(30), async {
        while let Ok(Some(line)) = lines.next_line().await {
            debug!(cloudflared = %line);
            if let Some(matched) = url_regex.find(&line) {
                return Some(matched.as_str().to_owned());
            }
        }
        None
    })
    .await;

    match discovered {
        Ok(Some(url)) => {
            // Drain remaining stderr in background so the pipe buffer never blocks cloudflared.
            tokio::spawn(async move {
                while let Ok(Some(line)) = lines.next_line().await {
                    debug!(cloudflared = %line);
                }
            });
            Ok(ActiveTunnel {
                kind: TunnelKind::CloudflareQuick,
                public_url: url,
                child: Some(child),
            })
        }
        Ok(None) => {
            let _ = child.kill().await;
            Err(TunnelError::ProcessFailed(
                "cloudflared exited before publishing a trycloudflare.com URL".to_owned(),
            ))
        }
        Err(_) => {
            let _ = child.kill().await;
            Err(TunnelError::StartupTimeout {
                provider: "Cloudflare Quick Tunnel",
            })
        }
    }
}

async fn start_cloudflare_named(config: &TunnelConfig) -> TunnelResult<ActiveTunnel> {
    let bin = resolve_or_install_cloudflared(config.cloudflared_bin.as_deref()).await?;

    let token = config
        .cloudflare_token
        .clone()
        .or_else(|| std::env::var("CLOUDFLARE_TUNNEL_TOKEN").ok())
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| {
            TunnelError::InvalidConfig(
                "Cloudflare Named Tunnel requires `tunnel.cloudflare_token` or `CLOUDFLARE_TUNNEL_TOKEN`"
                    .to_owned(),
            )
        })?;

    let public_url = config
        .public_url
        .as_deref()
        .map(str::trim)
        .filter(|s| s.starts_with("https://"))
        .map(|s| s.trim_end_matches('/').to_owned())
        .ok_or_else(|| {
            TunnelError::InvalidConfig(
                "Cloudflare Named Tunnel requires an https:// `tunnel.public_url` (your configured hostname)"
                    .to_owned(),
            )
        })?;

    let mut child = Command::new(&bin)
        .args(["tunnel", "--no-autoupdate", "run"])
        .env("TUNNEL_TOKEN", &token)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .map_err(|err| {
            if err.kind() == std::io::ErrorKind::NotFound {
                TunnelError::BinaryNotFound {
                    binary: bin.display().to_string(),
                    hint: "Install cloudflared from https://developers.cloudflare.com/cloudflare-one/connections/connect-networks/downloads/".to_owned(),
                }
            } else {
                TunnelError::ProcessFailed(err.to_string())
            }
        })?;

    if let Some(stderr) = child.stderr.take() {
        tokio::spawn(async move {
            let mut lines = BufReader::new(stderr).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                debug!(cloudflared = %line);
            }
        });
    }

    Ok(ActiveTunnel {
        kind: TunnelKind::CloudflareNamed,
        public_url,
        child: Some(child),
    })
}

async fn start_tailscale_funnel(
    config: &TunnelConfig,
    local_port: u16,
) -> TunnelResult<ActiveTunnel> {
    let bin = config
        .tailscale_bin
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or("tailscale");

    let public_url = if let Some(explicit) = config
        .public_url
        .as_deref()
        .map(str::trim)
        .filter(|s| s.starts_with("https://"))
    {
        explicit.trim_end_matches('/').to_owned()
    } else {
        discover_tailscale_dns_name(bin).await?
    };

    let port_arg = local_port.to_string();
    let mut child = Command::new(bin)
        .args(["funnel", &port_arg])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .map_err(|err| {
            if err.kind() == std::io::ErrorKind::NotFound {
                TunnelError::BinaryNotFound {
                    binary: bin.to_owned(),
                    hint: "Install Tailscale from https://tailscale.com/download and enable Funnel on your tailnet.".to_owned(),
                }
            } else {
                TunnelError::ProcessFailed(err.to_string())
            }
        })?;

    if let Some(stderr) = child.stderr.take() {
        tokio::spawn(async move {
            let mut lines = BufReader::new(stderr).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                warn!(tailscale = %line);
            }
        });
    }

    Ok(ActiveTunnel {
        kind: TunnelKind::TailscaleFunnel,
        public_url,
        child: Some(child),
    })
}

async fn discover_tailscale_dns_name(bin: &str) -> TunnelResult<String> {
    let output = Command::new(bin)
        .args(["status", "--json"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .await
        .map_err(|err| {
            if err.kind() == std::io::ErrorKind::NotFound {
                TunnelError::BinaryNotFound {
                    binary: bin.to_owned(),
                    hint: "Install Tailscale from https://tailscale.com/download.".to_owned(),
                }
            } else {
                TunnelError::ProcessFailed(err.to_string())
            }
        })?;

    if !output.status.success() {
        return Err(TunnelError::ProcessFailed(
            String::from_utf8_lossy(&output.stderr).trim().to_owned(),
        ));
    }

    let parsed: serde_json::Value = serde_json::from_slice(&output.stdout)
        .map_err(|e| TunnelError::ProcessFailed(format!("invalid tailscale status JSON: {e}")))?;

    let dns_name = parsed
        .pointer("/Self/DNSName")
        .and_then(serde_json::Value::as_str)
        .map(|s| s.trim_end_matches('.'))
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            TunnelError::InvalidConfig(
                "could not determine Tailscale MagicDNS hostname; set `tunnel.public_url` explicitly"
                    .to_owned(),
            )
        })?;

    Ok(format!("https://{dns_name}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn direct_tunnel_defaults_to_localhost() {
        let cfg = TunnelConfig {
            kind: TunnelKind::None,
            ..TunnelConfig::default()
        };
        let active = start_tunnel(&cfg, 7878).await;
        assert!(active.is_ok());
        if let Ok(active) = active {
            assert_eq!(active.public_url(), "http://127.0.0.1:7878");
            assert_eq!(active.mcp_endpoint_url(), "http://127.0.0.1:7878/mcp");
        }
    }

    #[tokio::test]
    async fn direct_tunnel_respects_custom_public_url() {
        let cfg = TunnelConfig {
            kind: TunnelKind::None,
            public_url: Some("https://forge.example.com/".to_owned()),
            ..TunnelConfig::default()
        };
        let active = start_tunnel(&cfg, 7878).await;
        assert!(active.is_ok());
        if let Ok(active) = active {
            assert_eq!(active.public_url(), "https://forge.example.com");
            assert_eq!(active.mcp_endpoint_url(), "https://forge.example.com/mcp");
        }
    }
}
