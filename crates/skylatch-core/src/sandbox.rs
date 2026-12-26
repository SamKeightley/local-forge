//! Strict repository path sandboxing and traversal prevention.

use std::path::{Component, Path, PathBuf};

use crate::error::{CoreError, CoreResult};

/// A verified, canonicalized filesystem path guaranteed to reside inside its
/// parent [`WorkspaceSandbox`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SandboxedPath {
    absolute: PathBuf,
    relative: PathBuf,
}

impl SandboxedPath {
    /// Returns the canonical absolute filesystem path.
    pub fn absolute(&self) -> &Path {
        &self.absolute
    }

    /// Returns the normalized path relative to the repository root.
    pub fn relative(&self) -> &Path {
        &self.relative
    }

    /// Returns the relative path formatted with forward slashes for portable
    /// tool output across Windows, macOS, and Linux.
    pub fn display_relative(&self) -> String {
        self.relative
            .components()
            .filter_map(|c| match c {
                Component::Normal(os) => Some(os.to_string_lossy().into_owned()),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join("/")
    }
}

/// Enforces strict filesystem containment within a single repository root.
#[derive(Debug, Clone)]
pub struct WorkspaceSandbox {
    root: PathBuf,
    protect_env_files: bool,
}

impl WorkspaceSandbox {
    /// Creates a new sandbox rooted at `root`.
    ///
    /// # Errors
    ///
    /// Returns [`CoreError::InvalidRepoPath`] if `root` does not exist or is
    /// not a directory, or [`CoreError::Io`] if canonicalization fails.
    pub fn new(root: &Path, protect_env_files: bool) -> CoreResult<Self> {
        if !root.is_dir() {
            return Err(CoreError::InvalidRepoPath(root.to_path_buf()));
        }

        let canonical_root = std::fs::canonicalize(root).map_err(|source| CoreError::Io {
            path: root.to_path_buf(),
            source,
        })?;

        Ok(Self {
            root: canonical_root,
            protect_env_files,
        })
    }

    /// Returns the canonical root directory of this sandbox.
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Validates a caller-supplied relative path against traversal, NTFS ADS
    /// stream syntax, `.git` internals, and optional `.env*` protection without
    /// requiring the path to exist on disk.
    ///
    /// # Errors
    ///
    /// Returns [`CoreError::PathEscape`] or [`CoreError::ProtectedPath`].
    pub fn validate_relative_path(&self, requested: &str) -> CoreResult<PathBuf> {
        let relative = sanitize_relative_path(requested, &self.root)?;
        self.check_protected(&relative)?;
        Ok(relative)
    }

    /// Resolves an existing file or directory path relative to the repository root.
    ///
    /// Rejects absolute paths, `..` traversal, symlink escapes outside the root,
    /// NTFS Alternate Data Streams, and protected files (`.git` internals and
    /// optional `.env*` files).
    ///
    /// # Errors
    ///
    /// Returns [`CoreError::PathEscape`], [`CoreError::ProtectedPath`], or
    /// [`CoreError::Io`].
    pub fn resolve_existing(&self, requested: &str) -> CoreResult<SandboxedPath> {
        let relative = self.validate_relative_path(requested)?;

        let candidate = self.root.join(&relative);
        let canonical = std::fs::canonicalize(&candidate).map_err(|source| CoreError::Io {
            path: candidate,
            source,
        })?;

        if !canonical.starts_with(&self.root) {
            return Err(CoreError::PathEscape {
                requested: requested.to_owned(),
                root: self.root.clone(),
            });
        }

        let verified_relative = canonical
            .strip_prefix(&self.root)
            .map_err(|_| CoreError::PathEscape {
                requested: requested.to_owned(),
                root: self.root.clone(),
            })?
            .to_path_buf();

        self.check_protected(&verified_relative)?;

        Ok(SandboxedPath {
            absolute: canonical,
            relative: verified_relative,
        })
    }

    /// Resolves a path that may not exist yet (for file creation or writes).
    ///
    /// Uses `symlink_metadata` (never following symlinks during existence checks)
    /// so dangling symlinks pointing outside the repository or into `.git/` are
    /// rejected instead of followed on write.
    ///
    /// # Errors
    ///
    /// Returns [`CoreError::PathEscape`], [`CoreError::ProtectedPath`], or
    /// [`CoreError::Io`].
    pub fn resolve_for_write(&self, requested: &str) -> CoreResult<SandboxedPath> {
        let relative = self.validate_relative_path(requested)?;
        if relative.as_os_str().is_empty() {
            return Err(CoreError::ProtectedPath(
                "cannot write directly to repository root".to_owned(),
            ));
        }

        let candidate = self.root.join(&relative);
        if let Ok(meta) = std::fs::symlink_metadata(&candidate) {
            if meta.file_type().is_symlink() {
                // Reject dangling symlinks outright; for live symlinks, verify
                // the canonical target stays strictly inside the sandbox and unprotected.
                let canonical =
                    std::fs::canonicalize(&candidate).map_err(|_| CoreError::PathEscape {
                        requested: requested.to_owned(),
                        root: self.root.clone(),
                    })?;
                if !canonical.starts_with(&self.root) {
                    return Err(CoreError::PathEscape {
                        requested: requested.to_owned(),
                        root: self.root.clone(),
                    });
                }
                let verified_relative = canonical
                    .strip_prefix(&self.root)
                    .map_err(|_| CoreError::PathEscape {
                        requested: requested.to_owned(),
                        root: self.root.clone(),
                    })?
                    .to_path_buf();
                self.check_protected(&verified_relative)?;
                return Ok(SandboxedPath {
                    absolute: canonical,
                    relative: verified_relative,
                });
            }
            return self.resolve_existing(requested);
        }

        // Walk upward using symlink_metadata (not Path::exists) so dangling symlink
        // ancestors are caught rather than skipped over.
        let mut tail_segments = Vec::new();
        let mut cursor = candidate.as_path();
        while std::fs::symlink_metadata(cursor).is_err() {
            let Some(file_name) = cursor.file_name() else {
                return Err(CoreError::PathEscape {
                    requested: requested.to_owned(),
                    root: self.root.clone(),
                });
            };
            tail_segments.push(file_name.to_os_string());
            let Some(parent) = cursor.parent() else {
                return Err(CoreError::PathEscape {
                    requested: requested.to_owned(),
                    root: self.root.clone(),
                });
            };
            cursor = parent;
        }

        if let Ok(meta) = std::fs::symlink_metadata(cursor)
            && meta.file_type().is_symlink()
            && std::fs::canonicalize(cursor).is_err()
        {
            return Err(CoreError::PathEscape {
                requested: requested.to_owned(),
                root: self.root.clone(),
            });
        }

        let canonical_ancestor = std::fs::canonicalize(cursor).map_err(|source| CoreError::Io {
            path: cursor.to_path_buf(),
            source,
        })?;

        if !canonical_ancestor.starts_with(&self.root) {
            return Err(CoreError::PathEscape {
                requested: requested.to_owned(),
                root: self.root.clone(),
            });
        }

        let mut absolute = canonical_ancestor;
        for segment in tail_segments.into_iter().rev() {
            absolute.push(segment);
        }

        let verified_relative = absolute
            .strip_prefix(&self.root)
            .map_err(|_| CoreError::PathEscape {
                requested: requested.to_owned(),
                root: self.root.clone(),
            })?
            .to_path_buf();

        self.check_protected(&verified_relative)?;

        Ok(SandboxedPath {
            absolute,
            relative: verified_relative,
        })
    }

    fn check_protected(&self, relative: &Path) -> CoreResult<()> {
        for component in relative.components() {
            if let Component::Normal(segment) = component {
                let text = segment.to_string_lossy();
                if text.eq_ignore_ascii_case(".git") {
                    return Err(CoreError::ProtectedPath(relative.display().to_string()));
                }
            }
        }

        if self.protect_env_files
            && let Some(file_name) = relative.file_name()
        {
            let lower = file_name.to_string_lossy().to_ascii_lowercase();
            let is_example = lower.ends_with(".example")
                || lower.ends_with(".sample")
                || lower.ends_with(".template");
            if (lower == ".env" || lower.starts_with(".env.")) && !is_example {
                return Err(CoreError::ProtectedPath(relative.display().to_string()));
            }
        }

        Ok(())
    }
}

/// Validates and normalizes a caller-supplied relative path string.
fn sanitize_relative_path(requested: &str, root: &Path) -> CoreResult<PathBuf> {
    let trimmed = requested.trim();
    if trimmed.is_empty() || trimmed == "." || trimmed == "./" {
        return Ok(PathBuf::new());
    }

    if trimmed.contains('\0') {
        return Err(CoreError::PathEscape {
            requested: requested.to_owned(),
            root: root.to_path_buf(),
        });
    }

    // Normalize backslashes on all platforms so Windows-style escapes are caught uniformly.
    let normalized = trimmed.replace('\\', "/");
    let path = Path::new(&normalized);

    let mut clean = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::Normal(part) => {
                // Block Windows NTFS Alternate Data Streams (e.g., `.env::$DATA`, `.git:stream`)
                // and drive-prefixed segments uniformly on all platforms.
                if part.to_string_lossy().contains(':') {
                    return Err(CoreError::PathEscape {
                        requested: requested.to_owned(),
                        root: root.to_path_buf(),
                    });
                }
                clean.push(part);
            }
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                return Err(CoreError::PathEscape {
                    requested: requested.to_owned(),
                    root: root.to_path_buf(),
                });
            }
        }
    }

    Ok(clean)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sandbox_blocks_traversal_and_protected_files() {
        let dir = tempfile::tempdir().ok();
        assert!(dir.is_some());
        if let Some(dir) = dir {
            let src = dir.path().join("src");
            assert!(std::fs::create_dir_all(&src).is_ok());
            assert!(std::fs::write(src.join("main.rs"), "fn main() {}").is_ok());
            assert!(std::fs::write(dir.path().join(".env"), "SECRET=1").is_ok());
            assert!(std::fs::write(dir.path().join(".env.example"), "SECRET=").is_ok());

            let sandbox = WorkspaceSandbox::new(dir.path(), true);
            assert!(sandbox.is_ok());
            if let Ok(sandbox) = sandbox {
                assert!(sandbox.resolve_existing("src/main.rs").is_ok());
                assert!(sandbox.resolve_existing(".env.example").is_ok());
                assert!(matches!(
                    sandbox.resolve_existing(".env"),
                    Err(CoreError::ProtectedPath(_))
                ));
                assert!(matches!(
                    sandbox.resolve_existing("../outside.txt"),
                    Err(CoreError::PathEscape { .. })
                ));
                assert!(matches!(
                    sandbox.resolve_for_write(".git/config"),
                    Err(CoreError::ProtectedPath(_))
                ));
                assert!(sandbox.resolve_for_write("src/new_module/mod.rs").is_ok());

                // Windows NTFS Alternate Data Stream bypasses must be rejected.
                assert!(matches!(
                    sandbox.resolve_for_write(".env::$DATA"),
                    Err(CoreError::PathEscape { .. })
                ));
                assert!(matches!(
                    sandbox.resolve_for_write(".env.local:x.example"),
                    Err(CoreError::PathEscape { .. })
                ));
                assert!(matches!(
                    sandbox.resolve_for_write(".git:stream"),
                    Err(CoreError::PathEscape { .. })
                ));
            }
        }
    }

    #[test]
    fn sandbox_blocks_dangling_symlink_on_write() {
        let dir = tempfile::tempdir().ok();
        assert!(dir.is_some());
        if let Some(dir) = dir {
            let link_path = dir.path().join("dangling_link");
            let target = Path::new("..").join("outside_new_file.txt");

            #[cfg(unix)]
            let created = std::os::unix::fs::symlink(&target, &link_path).is_ok();
            #[cfg(windows)]
            let created = std::os::windows::fs::symlink_file(&target, &link_path).is_ok();

            if created {
                let sandbox = WorkspaceSandbox::new(dir.path(), true);
                assert!(sandbox.is_ok());
                if let Ok(sandbox) = sandbox {
                    assert!(matches!(
                        sandbox.resolve_for_write("dangling_link"),
                        Err(CoreError::PathEscape { .. })
                    ));
                }
            }
        }
    }
}
