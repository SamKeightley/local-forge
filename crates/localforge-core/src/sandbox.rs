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

    /// Resolves an existing file or directory path relative to the repository root.
    ///
    /// Rejects absolute paths, `..` traversal, symlink escapes outside the root,
    /// and protected files (such as `.git` internals and optional `.env*` files).
    ///
    /// # Errors
    ///
    /// Returns [`CoreError::PathEscape`], [`CoreError::ProtectedPath`], or
    /// [`CoreError::Io`].
    pub fn resolve_existing(&self, requested: &str) -> CoreResult<SandboxedPath> {
        let relative = sanitize_relative_path(requested, &self.root)?;
        self.check_protected(&relative)?;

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
    /// Canonicalizes the deepest existing ancestor directory to verify no
    /// symlink escapes the repository root, then appends the remaining normal
    /// path segments.
    ///
    /// # Errors
    ///
    /// Returns [`CoreError::PathEscape`], [`CoreError::ProtectedPath`], or
    /// [`CoreError::Io`].
    pub fn resolve_for_write(&self, requested: &str) -> CoreResult<SandboxedPath> {
        let relative = sanitize_relative_path(requested, &self.root)?;
        if relative.as_os_str().is_empty() {
            return Err(CoreError::ProtectedPath(
                "cannot write directly to repository root".to_owned(),
            ));
        }
        self.check_protected(&relative)?;

        let candidate = self.root.join(&relative);
        if candidate.exists() {
            return self.resolve_existing(requested);
        }

        // Walk upward until we find an existing ancestor, canonicalize it, and verify containment.
        let mut tail_segments = Vec::new();
        let mut cursor = candidate.as_path();
        while !cursor.exists() {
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
            Component::Normal(part) => clean.push(part),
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
            }
        }
    }
}
