//! Zero-install automatic provisioning of the pinned official `cloudflared` binary.
//!
//! Checks `PATH` first, then `<data_local_dir>/localforge/bin/cloudflared(.exe)`.
//! If missing, downloads the pinned official release directly over HTTPS-only
//! transport, verifies its exact SHA-256 checksum before writing or extracting,
//! and atomically moves the verified binary into place.

use std::path::PathBuf;
use std::process::Stdio;
use std::time::Duration;

use sha2::{Digest, Sha256};
use tokio::process::Command;
use tracing::info;
use uuid::Uuid;

use crate::{TunnelError, TunnelResult};

/// Pinned official `cloudflared` release tag verified against Cloudflare's SHA-256 checksums.
const CLOUDFLARED_VERSION: &str = "2026.12.2";

/// Maximum permitted download size for a single `cloudflared` artifact (128 MiB).
const MAX_DOWNLOAD_BYTES: usize = 128 * 1024 * 1024;

/// Minimum sanity size for a `cloudflared` binary/archive (1 MiB).
const MIN_DOWNLOAD_BYTES: usize = 1024 * 1024;

struct DownloadSpec {
    url: &'static str,
    expected_sha256: &'static str,
    is_tgz: bool,
}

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

/// Resolves `cloudflared` or downloads the pinned, SHA-256-verified official
/// Cloudflare release binary into `LocalForge`'s managed cache if missing.
///
/// # Errors
///
/// Returns [`TunnelError`] if the current OS/architecture has no pinned binary
/// mapping, the download fails, or SHA-256 verification does not match.
pub async fn resolve_or_install_cloudflared(configured_bin: Option<&str>) -> TunnelResult<PathBuf> {
    if let Some(found) = find_existing_cloudflared(configured_bin).await {
        return Ok(found);
    }

    install_managed_cloudflared().await
}

/// Downloads the pinned official `cloudflared` release binary for this platform,
/// verifies its SHA-256 checksum, and installs it atomically into [`managed_cloudflared_path`].
///
/// # Errors
///
/// Returns [`TunnelError::ProcessFailed`] on network, checksum, archive, or filesystem errors.
#[allow(clippy::too_many_lines)]
pub async fn install_managed_cloudflared() -> TunnelResult<PathBuf> {
    let spec = official_download_spec().ok_or_else(|| {
        TunnelError::ProcessFailed(
            "automatic cloudflared download is not available for this OS/architecture; install cloudflared manually".to_owned(),
        )
    })?;

    let target = managed_cloudflared_path();
    let dest_dir = target
        .parent()
        .ok_or_else(|| TunnelError::ProcessFailed("invalid target directory".to_owned()))?;
    tokio::fs::create_dir_all(dest_dir).await.map_err(|e| {
        TunnelError::ProcessFailed(format!("failed to create managed bin directory: {e}"))
    })?;

    info!(
        version = CLOUDFLARED_VERSION,
        url = spec.url,
        dest = %target.display(),
        "Downloading pinned official cloudflared binary"
    );

    let client = reqwest::Client::builder()
        .https_only(true)
        .timeout(Duration::from_secs(120))
        .user_agent(concat!("localforge/", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|e| TunnelError::ProcessFailed(format!("HTTP client error: {e}")))?;

    let mut resp =
        client.get(spec.url).send().await.map_err(|e| {
            TunnelError::ProcessFailed(format!("failed to download cloudflared: {e}"))
        })?;

    if !resp.status().is_success() {
        return Err(TunnelError::ProcessFailed(format!(
            "cloudflared download returned HTTP {}",
            resp.status()
        )));
    }

    let mut bytes = Vec::new();
    while let Some(chunk) = resp.chunk().await.map_err(|e| {
        TunnelError::ProcessFailed(format!("failed reading cloudflared download stream: {e}"))
    })? {
        if bytes.len().saturating_add(chunk.len()) > MAX_DOWNLOAD_BYTES {
            return Err(TunnelError::ProcessFailed(
                "downloaded cloudflared artifact exceeded 128 MiB safety limit".to_owned(),
            ));
        }
        bytes.extend_from_slice(&chunk);
    }

    if bytes.len() < MIN_DOWNLOAD_BYTES {
        return Err(TunnelError::ProcessFailed(
            "downloaded cloudflared artifact was unexpectedly small".to_owned(),
        ));
    }

    let actual_sha256 = hex::encode(Sha256::digest(&bytes));
    if !actual_sha256.eq_ignore_ascii_case(spec.expected_sha256) {
        return Err(TunnelError::ProcessFailed(format!(
            "cloudflared SHA-256 verification failed: expected {}, got {actual_sha256}",
            spec.expected_sha256
        )));
    }

    let nonce = Uuid::new_v4();
    if spec.is_tgz {
        let archive_path = dest_dir.join(format!(".cloudflared-{nonce}.tgz"));
        let extract_dir = dest_dir.join(format!(".cloudflared-extract-{nonce}"));
        tokio::fs::create_dir_all(&extract_dir).await.map_err(|e| {
            TunnelError::ProcessFailed(format!("failed creating extraction temp dir: {e}"))
        })?;
        tokio::fs::write(&archive_path, &bytes).await.map_err(|e| {
            TunnelError::ProcessFailed(format!("failed saving cloudflared archive: {e}"))
        })?;

        // Inspect archive member paths before extraction to prevent tar-slip / symlink attacks.
        let list_out = Command::new("tar")
            .args(["-tzf", &archive_path.to_string_lossy()])
            .stdin(Stdio::null())
            .output()
            .await
            .map_err(|e| {
                TunnelError::ProcessFailed(format!("failed inspecting archive contents: {e}"))
            })?;
        let members = String::from_utf8_lossy(&list_out.stdout);
        let safe_members = list_out.status.success()
            && !members.trim().is_empty()
            && members.lines().all(|line| {
                let trimmed = line.trim().trim_start_matches("./");
                trimmed == "cloudflared"
            });
        if !safe_members {
            let _ = tokio::fs::remove_file(&archive_path).await;
            let _ = tokio::fs::remove_dir_all(&extract_dir).await;
            return Err(TunnelError::ProcessFailed(
                "cloudflared archive contained unexpected or unsafe member paths".to_owned(),
            ));
        }

        let status = Command::new("tar")
            .args([
                "-xzf",
                &archive_path.to_string_lossy(),
                "-C",
                &extract_dir.to_string_lossy(),
            ])
            .stdin(Stdio::null())
            .status()
            .await
            .map_err(|e| TunnelError::ProcessFailed(format!("failed extracting archive: {e}")))?;
        let _ = tokio::fs::remove_file(&archive_path).await;
        if !status.success() {
            let _ = tokio::fs::remove_dir_all(&extract_dir).await;
            return Err(TunnelError::ProcessFailed(
                "tar failed while extracting cloudflared archive".to_owned(),
            ));
        }

        let extracted_bin = extract_dir.join("cloudflared");
        set_executable_before_rename(&extracted_bin).await?;
        let rename_res = tokio::fs::rename(&extracted_bin, &target).await;
        let _ = tokio::fs::remove_dir_all(&extract_dir).await;
        rename_res.map_err(|e| {
            TunnelError::ProcessFailed(format!("failed finalizing cloudflared binary: {e}"))
        })?;
    } else {
        let tmp = dest_dir.join(format!(".cloudflared-{nonce}.download"));
        tokio::fs::write(&tmp, &bytes).await.map_err(|e| {
            TunnelError::ProcessFailed(format!("failed writing cloudflared binary: {e}"))
        })?;
        set_executable_before_rename(&tmp).await?;
        if let Err(e) = tokio::fs::rename(&tmp, &target).await {
            let _ = tokio::fs::remove_file(&tmp).await;
            return Err(TunnelError::ProcessFailed(format!(
                "failed finalizing cloudflared binary: {e}"
            )));
        }
    }

    info!(
        version = CLOUDFLARED_VERSION,
        sha256 = spec.expected_sha256,
        dest = %target.display(),
        "Verified managed cloudflared binary ready"
    );
    Ok(target)
}

#[cfg(unix)]
async fn set_executable_before_rename(path: &std::path::Path) -> TunnelResult<()> {
    use std::os::unix::fs::PermissionsExt as _;
    let perms = std::fs::Permissions::from_mode(0o755);
    tokio::fs::set_permissions(path, perms)
        .await
        .map_err(|e| TunnelError::ProcessFailed(format!("chmod failed: {e}")))
}

#[cfg(not(unix))]
#[allow(clippy::unused_async)]
async fn set_executable_before_rename(_path: &std::path::Path) -> TunnelResult<()> {
    Ok(())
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

const fn official_download_spec() -> Option<DownloadSpec> {
    if cfg!(all(target_os = "windows", target_arch = "x86_64")) {
        Some(DownloadSpec {
            url: "https://github.com/cloudflare/cloudflared/releases/download/2026.12.2/cloudflared-windows-amd64.exe",
            expected_sha256: "6957105acaf646bd45a85f651057bde93738a7124dc41d6324f8abfe530a7264",
            is_tgz: false,
        })
    } else if cfg!(all(target_os = "windows", target_arch = "x86")) {
        Some(DownloadSpec {
            url: "https://github.com/cloudflare/cloudflared/releases/download/2026.12.2/cloudflared-windows-386.exe",
            expected_sha256: "017709a6d7e6bebb1e6691a0e856002a78ba1431531a31495ce85a04c69305b1",
            is_tgz: false,
        })
    } else if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        Some(DownloadSpec {
            url: "https://github.com/cloudflare/cloudflared/releases/download/2026.12.2/cloudflared-linux-amd64",
            expected_sha256: "758796d8fdea3c095a6899865e50a7a80b99d12d63a6e0e881ac14dcb1da51c2",
            is_tgz: false,
        })
    } else if cfg!(all(target_os = "linux", target_arch = "aarch64")) {
        Some(DownloadSpec {
            url: "https://github.com/cloudflare/cloudflared/releases/download/2026.12.2/cloudflared-linux-arm64",
            expected_sha256: "4dcab96c353485a9b7f3919c2762f2875560553469460c821a696b6f16e2d947",
            is_tgz: false,
        })
    } else if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
        Some(DownloadSpec {
            url: "https://github.com/cloudflare/cloudflared/releases/download/2026.12.2/cloudflared-darwin-arm64.tgz",
            expected_sha256: "fc141a98e7ea45a691b9c5b72fde614b1e5f17bf4ae3e499084a8da6d6595082",
            is_tgz: true,
        })
    } else if cfg!(all(target_os = "macos", target_arch = "x86_64")) {
        Some(DownloadSpec {
            url: "https://github.com/cloudflare/cloudflared/releases/download/2026.12.2/cloudflared-darwin-amd64.tgz",
            expected_sha256: "9baf2bba0c2d8e7cf4e78e7a452cd69a045d4c02d4b46e2267d2bb8e5230bbe7",
            is_tgz: true,
        })
    } else {
        None
    }
}
