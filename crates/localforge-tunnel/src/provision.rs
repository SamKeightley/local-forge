//! Zero-install automatic provisioning of the official `cloudflared` binary.
//!
//! Checks `PATH` first, then `<data_local_dir>/localforge/bin/cloudflared(.exe)`.
//! If missing, downloads the official platform binary directly from Cloudflare's
//! GitHub releases so users get working `https://*.trycloudflare.com` tunnels
//! with zero manual installation or `PATH` changes.

use std::path::PathBuf;
use std::process::Stdio;
use std::time::Duration;

use tokio::process::Command;
use tracing::info;

use crate::{TunnelError, TunnelResult};

/// Returns the managed local binary path where `LocalForge` caches `cloudflared`.
pub fn managed_cloudflared_path() -> PathBuf {
    let base = dirs::data_local_dir().unwrap_or_else(|| PathBuf::from("."));
    let bin_name = if cfg!(windows) {
        "cloudflared.exe"
    } else {
        "cloudflared"
    };
    base.join("localforge").join("bin").join(bin_name)
}

/// Resolves an existing `cloudflared` binary (`configured_bin`, `PATH`, or managed cache)
/// without downloading anything.
pub async fn find_existing_cloudflared(configured_bin: Option<&str>) -> Option<PathBuf> {
    if let Some(explicit) = configured_bin.map(str::trim).filter(|s| !s.is_empty()) {
        return Some(PathBuf::from(explicit));
    }

    if is_runnable("cloudflared").await {
        return Some(PathBuf::from("cloudflared"));
    }

    let managed = managed_cloudflared_path();
    if managed.is_file() {
        return Some(managed);
    }

    None
}

/// Resolves `cloudflared` or downloads the official Cloudflare release binary into
/// `LocalForge`'s managed cache if it is not installed yet.
///
/// # Errors
///
/// Returns [`TunnelError`] if the current OS/architecture has no official binary
/// mapping or the download fails.
pub async fn resolve_or_install_cloudflared(configured_bin: Option<&str>) -> TunnelResult<PathBuf> {
    if let Some(found) = find_existing_cloudflared(configured_bin).await {
        return Ok(found);
    }

    install_managed_cloudflared().await
}

/// Downloads the official `cloudflared` release binary for this platform into
/// [`managed_cloudflared_path`].
///
/// # Errors
///
/// Returns [`TunnelError::ProcessFailed`] on network or filesystem errors.
pub async fn install_managed_cloudflared() -> TunnelResult<PathBuf> {
    let (url, is_tgz) = official_download_spec().ok_or_else(|| {
        TunnelError::ProcessFailed(
            "automatic cloudflared download is not available for this OS/architecture; install cloudflared manually".to_owned(),
        )
    })?;

    let target = managed_cloudflared_path();
    if let Some(parent) = target.parent() {
        tokio::fs::create_dir_all(parent).await.map_err(|e| {
            TunnelError::ProcessFailed(format!("failed to create managed bin directory: {e}"))
        })?;
    }

    info!(url = url, dest = %target.display(), "Downloading official cloudflared binary for zero-setup HTTPS tunneling");

    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(120))
        .user_agent(concat!("localforge/", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|e| TunnelError::ProcessFailed(format!("HTTP client error: {e}")))?;

    let resp =
        client.get(url).send().await.map_err(|e| {
            TunnelError::ProcessFailed(format!("failed to download cloudflared: {e}"))
        })?;

    if !resp.status().is_success() {
        return Err(TunnelError::ProcessFailed(format!(
            "cloudflared download returned HTTP {}",
            resp.status()
        )));
    }

    let bytes = resp.bytes().await.map_err(|e| {
        TunnelError::ProcessFailed(format!("failed reading cloudflared download stream: {e}"))
    })?;

    if bytes.len() < 1024 * 1024 {
        return Err(TunnelError::ProcessFailed(
            "downloaded cloudflared artifact was unexpectedly small".to_owned(),
        ));
    }

    if is_tgz {
        let archive_path = target.with_extension("tgz");
        tokio::fs::write(&archive_path, &bytes).await.map_err(|e| {
            TunnelError::ProcessFailed(format!("failed saving cloudflared archive: {e}"))
        })?;
        let dest_dir = target
            .parent()
            .ok_or_else(|| TunnelError::ProcessFailed("invalid target directory".to_owned()))?;
        let status = Command::new("tar")
            .args([
                "-xzf",
                &archive_path.to_string_lossy(),
                "-C",
                &dest_dir.to_string_lossy(),
            ])
            .stdin(Stdio::null())
            .status()
            .await
            .map_err(|e| TunnelError::ProcessFailed(format!("failed extracting archive: {e}")))?;
        let _ = tokio::fs::remove_file(&archive_path).await;
        if !status.success() {
            return Err(TunnelError::ProcessFailed(
                "tar failed while extracting cloudflared archive".to_owned(),
            ));
        }
    } else {
        let tmp = target.with_extension("download");
        tokio::fs::write(&tmp, &bytes).await.map_err(|e| {
            TunnelError::ProcessFailed(format!("failed writing cloudflared binary: {e}"))
        })?;
        tokio::fs::rename(&tmp, &target).await.map_err(|e| {
            TunnelError::ProcessFailed(format!("failed finalizing cloudflared binary: {e}"))
        })?;
    }

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let perms = std::fs::Permissions::from_mode(0o755);
        tokio::fs::set_permissions(&target, perms)
            .await
            .map_err(|e| TunnelError::ProcessFailed(format!("chmod failed: {e}")))?;
    }

    info!(dest = %target.display(), "Managed cloudflared binary ready");
    Ok(target)
}

async fn is_runnable(bin: &str) -> bool {
    Command::new(bin)
        .arg("--version")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .await
        .is_ok_and(|s| s.success())
}

const fn official_download_spec() -> Option<(&'static str, bool)> {
    if cfg!(all(target_os = "windows", target_arch = "x86_64")) {
        Some((
            "https://github.com/cloudflare/cloudflared/releases/latest/download/cloudflared-windows-amd64.exe",
            false,
        ))
    } else if cfg!(all(target_os = "windows", target_arch = "x86")) {
        Some((
            "https://github.com/cloudflare/cloudflared/releases/latest/download/cloudflared-windows-386.exe",
            false,
        ))
    } else if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        Some((
            "https://github.com/cloudflare/cloudflared/releases/latest/download/cloudflared-linux-amd64",
            false,
        ))
    } else if cfg!(all(target_os = "linux", target_arch = "aarch64")) {
        Some((
            "https://github.com/cloudflare/cloudflared/releases/latest/download/cloudflared-linux-arm64",
            false,
        ))
    } else if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
        Some((
            "https://github.com/cloudflare/cloudflared/releases/latest/download/cloudflared-darwin-arm64.tgz",
            true,
        ))
    } else if cfg!(all(target_os = "macos", target_arch = "x86_64")) {
        Some((
            "https://github.com/cloudflare/cloudflared/releases/latest/download/cloudflared-darwin-amd64.tgz",
            true,
        ))
    } else {
        None
    }
}
