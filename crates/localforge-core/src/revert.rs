//! Bounded ring-buffered pre-mutation file snapshot store for 1-click Undo / Revert.

use std::collections::VecDeque;
use std::path::Path;
use std::sync::{Arc, Mutex};

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::error::{CoreError, CoreResult};
use crate::registry::WorkspaceRegistry;
use crate::sandbox::WorkspaceSandbox;

/// Maximum number of file-mutation checkpoints retained in memory.
const MAX_REVERT_ENTRIES: usize = 64;

/// Maximum total bytes retained across all checkpoints (32 MiB).
const MAX_REVERT_TOTAL_BYTES: usize = 32 * 1024 * 1024;

/// Maximum single-file size eligible for an in-memory revert snapshot (4 MiB).
const MAX_SINGLE_FILE_BYTES: u64 = 4 * 1024 * 1024;

/// Public serializable metadata describing a revertable file mutation.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RevertSummary {
    /// Unique checkpoint identifier linked from [`crate::AuditEvent::revert_id`].
    pub id: Uuid,
    /// UTC timestamp when the pre-mutation snapshot was captured.
    pub created_at: DateTime<Utc>,
    /// Target repository alias.
    pub repo: String,
    /// Normalized forward-slash relative path inside the repository.
    pub relative_path: String,
    /// Mutating tool name (`write_file`, `edit_file`, `multi_edit`, `delete_file`).
    pub tool: String,
    /// Actor that performed the mutation.
    pub actor: String,
    /// `true` if the file did not exist before the mutation (reverting deletes it).
    pub was_new_file: bool,
    /// Byte size of the pre-mutation snapshot (`0` when `was_new_file` is `true`).
    pub byte_len: usize,
    /// `true` once this checkpoint has already been reverted.
    pub reverted: bool,
}

#[derive(Debug, Clone)]
struct RevertEntry {
    summary: RevertSummary,
    previous_bytes: Option<Vec<u8>>,
}

/// Thread-safe, memory-bounded store of pre-mutation file snapshots enabling
/// 1-click Undo / Revert from Desktop, TUI, and Web Dashboard.
#[derive(Debug, Clone)]
pub struct RevertStore {
    inner: Arc<Mutex<VecDeque<RevertEntry>>>,
}

impl Default for RevertStore {
    fn default() -> Self {
        Self::new()
    }
}

impl RevertStore {
    /// Creates an empty [`RevertStore`].
    pub fn new() -> Self {
        Self {
            inner: Arc::new(Mutex::new(VecDeque::with_capacity(MAX_REVERT_ENTRIES))),
        }
    }

    /// Captures the pre-mutation state of `absolute_path` before a file write,
    /// edit, or delete.
    ///
    /// Returns `Some(checkpoint_id)` when captured, or `None` if the existing
    /// file exceeds the 4 MiB per-file snapshot ceiling.
    pub fn snapshot_before_mutation(
        &self,
        repo: &str,
        relative_path: &str,
        absolute_path: &Path,
        tool: &str,
        actor: &str,
    ) -> Option<Uuid> {
        let previous_bytes = match std::fs::symlink_metadata(absolute_path) {
            Ok(meta) => {
                if !meta.is_file() || meta.len() > MAX_SINGLE_FILE_BYTES {
                    return None;
                }
                Some(std::fs::read(absolute_path).ok()?)
            }
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => None,
            Err(_) => return None,
        };

        let byte_len = previous_bytes.as_ref().map_or(0, Vec::len);
        let id = Uuid::new_v4();
        let entry = RevertEntry {
            summary: RevertSummary {
                id,
                created_at: Utc::now(),
                repo: repo.to_owned(),
                relative_path: relative_path.to_owned(),
                tool: tool.to_owned(),
                actor: actor.to_owned(),
                was_new_file: previous_bytes.is_none(),
                byte_len,
                reverted: false,
            },
            previous_bytes,
        };

        let mut guard = self.inner.lock().ok()?;
        let mut total_bytes: usize = guard.iter().map(|e| e.summary.byte_len).sum();
        while guard.len() >= MAX_REVERT_ENTRIES
            || (total_bytes.saturating_add(byte_len) > MAX_REVERT_TOTAL_BYTES && !guard.is_empty())
        {
            if let Some(evicted) = guard.pop_front() {
                total_bytes = total_bytes.saturating_sub(evicted.summary.byte_len);
            }
        }
        guard.push_back(entry);
        Some(id)
    }

    /// Returns recent checkpoint summaries ordered newest-first.
    pub fn list_recent(&self) -> Vec<RevertSummary> {
        let Ok(guard) = self.inner.lock() else {
            return Vec::new();
        };
        guard.iter().rev().map(|e| e.summary.clone()).collect()
    }

    /// Looks up a single checkpoint summary by `id`.
    pub fn get_summary(&self, id: Uuid) -> Option<RevertSummary> {
        let guard = self.inner.lock().ok()?;
        guard
            .iter()
            .find(|e| e.summary.id == id)
            .map(|e| e.summary.clone())
    }

    /// Restores the file recorded in checkpoint `id` to its exact pre-mutation state,
    /// re-validating containment through [`WorkspaceSandbox`].
    ///
    /// # Errors
    ///
    /// Returns [`CoreError`] if the checkpoint or repository does not exist, was
    /// already reverted, escapes the repository sandbox, or fails disk I/O.
    pub fn revert(&self, id: Uuid, registry: &WorkspaceRegistry) -> CoreResult<RevertSummary> {
        let (summary_snapshot, previous_bytes) = {
            let guard = self
                .inner
                .lock()
                .map_err(|_| CoreError::RepoNotFound("revert store lock poisoned".to_owned()))?;
            let found = guard
                .iter()
                .find(|e| e.summary.id == id)
                .ok_or_else(|| CoreError::RepoNotFound(format!("revert checkpoint {id}")))?;
            if found.summary.reverted {
                return Err(CoreError::ProtectedPath(
                    "checkpoint has already been reverted".to_owned(),
                ));
            }
            (found.summary.clone(), found.previous_bytes.clone())
        };

        let repo_cfg = registry
            .list_repos()
            .into_iter()
            .find(|r| r.name == summary_snapshot.repo)
            .ok_or_else(|| CoreError::RepoNotFound(summary_snapshot.repo.clone()))?;

        let sandbox = WorkspaceSandbox::new(&repo_cfg.path, repo_cfg.protect_env_files)?;
        let relative = sandbox.validate_relative_path(&summary_snapshot.relative_path)?;
        let direct_candidate = sandbox.root().join(&relative);

        // Always validate write eligibility upfront so `.env*` / `.git` protection or
        // symlink escapes return an error instead of silently burning the checkpoint.
        let mut target = sandbox.resolve_for_write(&summary_snapshot.relative_path)?;

        if let Some(bytes) = previous_bytes {
            // If the path was replaced by a symlink, unlink the symlink itself so restoring
            // the original file never overwrites an intra-repository symlink target.
            if let Ok(meta) = std::fs::symlink_metadata(&direct_candidate) {
                if meta.file_type().is_symlink() {
                    std::fs::remove_file(&direct_candidate).map_err(|source| CoreError::Io {
                        path: direct_candidate.clone(),
                        source,
                    })?;
                    target = sandbox.resolve_for_write(&summary_snapshot.relative_path)?;
                } else if meta.is_dir() {
                    return Err(CoreError::ProtectedPath(
                        "cannot restore file checkpoint over a directory".to_owned(),
                    ));
                }
            }
            if let Some(parent) = target.absolute().parent() {
                std::fs::create_dir_all(parent).map_err(|source| CoreError::Io {
                    path: parent.to_path_buf(),
                    source,
                })?;
            }
            std::fs::write(target.absolute(), &bytes).map_err(|source| CoreError::Io {
                path: target.absolute().to_path_buf(),
                source,
            })?;
        } else {
            // File did not exist prior to mutation: unlink the entry at `direct_candidate`
            // without following a leaf symlink to another tracked file.
            match std::fs::symlink_metadata(&direct_candidate) {
                Ok(meta) if meta.is_dir() => {
                    return Err(CoreError::ProtectedPath(
                        "cannot revert newly created file over a directory".to_owned(),
                    ));
                }
                Ok(meta) if meta.file_type().is_symlink() => {
                    std::fs::remove_file(&direct_candidate).map_err(|source| CoreError::Io {
                        path: direct_candidate,
                        source,
                    })?;
                }
                Ok(_) => {
                    std::fs::remove_file(target.absolute()).map_err(|source| CoreError::Io {
                        path: target.absolute().to_path_buf(),
                        source,
                    })?;
                }
                Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
                Err(source) => {
                    return Err(CoreError::Io {
                        path: direct_candidate,
                        source,
                    });
                }
            }
        }

        let mut guard = self
            .inner
            .lock()
            .map_err(|_| CoreError::RepoNotFound("revert store lock poisoned".to_owned()))?;
        if let Some(entry) = guard.iter_mut().find(|e| e.summary.id == id) {
            entry.summary.reverted = true;
            return Ok(entry.summary.clone());
        }
        let mut out = summary_snapshot;
        out.reverted = true;
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{Config, PermissionTier};

    #[test]
    fn revert_store_restores_edited_and_deletes_newly_created_files() {
        let dir = tempfile::tempdir().ok();
        assert!(dir.is_some());
        let Some(dir) = dir else { return };

        let registry = WorkspaceRegistry::new(Config::default(), None);
        assert!(
            registry
                .add_repo(
                    "demo".to_owned(),
                    dir.path().to_path_buf(),
                    PermissionTier::ReadOnly,
                    None,
                )
                .is_ok()
        );

        let store = RevertStore::new();

        // 1. Snapshot before creating a brand-new file -> revert removes it.
        let new_file = dir.path().join("created.txt");
        let cp_new =
            store.snapshot_before_mutation("demo", "created.txt", &new_file, "write_file", "agent");
        assert!(cp_new.is_some());
        assert!(std::fs::write(&new_file, "new content").is_ok());
        assert!(new_file.exists());
        if let Some(id) = cp_new {
            let res = store.revert(id, &registry);
            assert!(res.is_ok());
            assert!(!new_file.exists());
            // Double revert must fail cleanly.
            assert!(store.revert(id, &registry).is_err());
        }

        // 2. Snapshot before editing an existing file -> revert restores original bytes.
        let existing = dir.path().join("lib.rs");
        assert!(std::fs::write(&existing, "pub fn v1() {}\n").is_ok());
        let cp_edit =
            store.snapshot_before_mutation("demo", "lib.rs", &existing, "edit_file", "agent");
        assert!(cp_edit.is_some());
        assert!(std::fs::write(&existing, "pub fn v2_broken() {}\n").is_ok());
        if let Some(id) = cp_edit {
            assert!(store.revert(id, &registry).is_ok());
            let restored = std::fs::read_to_string(&existing).unwrap_or_default();
            assert_eq!(restored, "pub fn v1() {}\n");
        }

        // 3. Reverting a newly created `.env.local` while `protect_env_files = true`
        // must fail cleanly and NOT mark the checkpoint as reverted.
        let _ = registry.update_repo("demo", None, None, Some(false), None);
        let env_file = dir.path().join(".env.local");
        let cp_env =
            store.snapshot_before_mutation("demo", ".env.local", &env_file, "write_file", "agent");
        assert!(std::fs::write(&env_file, "TOKEN=1\n").is_ok());
        let _ = registry.update_repo("demo", None, None, Some(true), None);
        if let Some(id) = cp_env {
            assert!(store.revert(id, &registry).is_err());
            assert_eq!(store.get_summary(id).map(|s| s.reverted), Some(false));
            assert!(env_file.exists());
        }
    }
}
