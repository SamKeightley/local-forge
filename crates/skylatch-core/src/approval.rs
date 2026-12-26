//! Interactive human-in-the-loop approval broker with unified diff previews,
//! scoped 15-minute session grants, and owner denial feedback notes.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use tokio::sync::{broadcast, oneshot};
use uuid::Uuid;

/// Upper bound on concurrent pending approvals to prevent memory exhaustion.
const MAX_PENDING_APPROVALS: usize = 256;

/// Upper bound on active scoped session grants retained concurrently.
const MAX_ACTIVE_GRANTS: usize = 128;

/// Default lifetime of a scoped `"approve_session"` grant (15 minutes).
const SESSION_GRANT_TTL_MINUTES: i64 = 15;

///Maximum character length for an owner-supplied denial/approval note.
const MAX_NOTE_CHARS: usize = 500;

/// Outcome chosen by the local user for a pending tool invocation.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ApprovalDecision {
    /// Allow this single tool invocation to proceed.
    Approve,
    /// Allow this invocation and auto-approve matching `(actor, repo, tool)` calls for 15 minutes.
    ApproveSession,
    /// Block the tool invocation and return a policy-denied error (plus optional note) to the agent.
    Deny,
}

impl ApprovalDecision {
    /// Returns `true` if this decision permits the tool invocation to execute.
    pub const fn is_allowed(self) -> bool {
        matches!(self, Self::Approve | Self::ApproveSession)
    }
}

/// Detailed outcome returned to the MCP tool dispatcher after evaluating approval.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApprovalOutcome {
    /// Whether execution is permitted.
    pub allowed: bool,
    /// Optional human-authored feedback note explaining a denial (returned to the agent).
    pub note: Option<String>,
    /// `true` if satisfied automatically by an active 15-minute [`SessionApprovalGrant`].
    pub auto_granted: bool,
}

/// Active 15-minute scoped auto-approval grant for a specific `(actor, repo, tool)` tuple.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionApprovalGrant {
    /// Unique identifier used to revoke the grant early from the UI.
    pub id: Uuid,
    /// Authenticated caller identity (e.g. `oauth:Gemini` or `bearer-token`).
    pub actor: String,
    /// Repository alias scoped by this grant.
    pub repo: String,
    /// MCP tool name scoped by this grant (e.g. `edit_file`).
    pub tool: String,
    /// UTC timestamp when the grant was created.
    pub created_at: DateTime<Utc>,
    /// UTC timestamp when the grant expires automatically.
    pub expires_at: DateTime<Utc>,
}

/// Public summary of an in-flight approval request displayed in Desktop, TUI, and Web Dashboard.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PendingApproval {
    /// Unique identifier for this approval request.
    pub id: Uuid,
    /// UTC timestamp when the request was created.
    pub created_at: DateTime<Utc>,
    /// Authenticated caller identity (e.g. `oauth:Claude` or `bearer-token`).
    pub actor: String,
    /// MCP tool name requesting execution (e.g. `run_command`, `git_push`, `edit_file`).
    pub tool: String,
    /// Target repository alias.
    pub repo: String,
    /// Concise human-readable description of the requested action and arguments.
    pub summary: String,
    /// Optional pre-execution unified diff or resolved command preview.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preview_diff: Option<String>,
}

/// Event broadcast over SSE to the local Web Dashboard whenever approval state changes.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ApprovalEvent {
    /// A new agent action is waiting for user approval.
    Requested {
        /// Pending approval metadata.
        approval: PendingApproval,
    },
    /// A previously pending request was resolved (approved, denied, expired, or cancelled).
    Resolved {
        /// Identifier of the resolved request.
        id: Uuid,
        /// Final resolution label (`"approved"`, `"approved_session"`, `"denied"`, `"expired"`, or `"cancelled"`).
        status: String,
    },
}

struct ResolutionPayload {
    decision: ApprovalDecision,
    note: Option<String>,
}

struct PendingEntry {
    info: PendingApproval,
    responder: oneshot::Sender<ResolutionPayload>,
}

/// RAII drop guard ensuring cancelled or disconnected approval futures never
/// leak stale entries in [`ApprovalBroker::pending`].
struct PendingCleanupGuard {
    pending: Arc<Mutex<HashMap<Uuid, PendingEntry>>>,
    events: broadcast::Sender<ApprovalEvent>,
    id: Uuid,
    armed: bool,
}

impl Drop for PendingCleanupGuard {
    fn drop(&mut self) {
        if !self.armed {
            return;
        }
        let removed = self
            .pending
            .lock()
            .ok()
            .and_then(|mut guard| guard.remove(&self.id))
            .is_some();
        if removed {
            let _ = self.events.send(ApprovalEvent::Resolved {
                id: self.id,
                status: "cancelled".to_owned(),
            });
        }
    }
}

/// Thread-safe broker coordinating interactive approval prompts and 15-minute
/// scoped session grants between MCP tool handlers and the local UIs.
#[derive(Clone)]
pub struct ApprovalBroker {
    pending: Arc<Mutex<HashMap<Uuid, PendingEntry>>>,
    grants: Arc<Mutex<Vec<SessionApprovalGrant>>>,
    events: broadcast::Sender<ApprovalEvent>,
    timeout: Duration,
}

impl std::fmt::Debug for ApprovalBroker {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ApprovalBroker")
            .field("timeout", &self.timeout)
            .finish_non_exhaustive()
    }
}

impl ApprovalBroker {
    /// Creates a new [`ApprovalBroker`] with the given per-request `timeout`.
    pub fn new(timeout: Duration) -> Self {
        let (events, _) = broadcast::channel(128);
        Self {
            pending: Arc::new(Mutex::new(HashMap::new())),
            grants: Arc::new(Mutex::new(Vec::new())),
            events,
            timeout,
        }
    }

    /// Requests interactive approval (without a diff preview) and returns the binary decision.
    pub async fn request_approval(
        &self,
        actor: String,
        tool: String,
        repo: String,
        summary: String,
    ) -> ApprovalDecision {
        let outcome = self
            .request_approval_with_preview(actor, tool, repo, summary, None)
            .await;
        if outcome.allowed {
            ApprovalDecision::Approve
        } else {
            ApprovalDecision::Deny
        }
    }

    /// Checks active 15-minute session grants first; if none match, enqueues a
    /// pending approval (with optional `preview_diff`) and awaits user resolution.
    pub async fn request_approval_with_preview(
        &self,
        actor: String,
        tool: String,
        repo: String,
        summary: String,
        preview_diff: Option<String>,
    ) -> ApprovalOutcome {
        // 1. Fast path: check active 15-minute scoped session grants.
        if self.has_matching_grant(&actor, &repo, &tool) {
            return ApprovalOutcome {
                allowed: true,
                note: None,
                auto_granted: true,
            };
        }

        let id = Uuid::new_v4();
        let info = PendingApproval {
            id,
            created_at: Utc::now(),
            actor: actor.clone(),
            tool: tool.clone(),
            repo: repo.clone(),
            summary,
            preview_diff,
        };
        let (tx, rx) = oneshot::channel();

        if let Ok(mut guard) = self.pending.lock() {
            if guard.len() >= MAX_PENDING_APPROVALS {
                return ApprovalOutcome {
                    allowed: false,
                    note: Some("too many concurrent pending approvals".to_owned()),
                    auto_granted: false,
                };
            }
            guard.insert(
                id,
                PendingEntry {
                    info: info.clone(),
                    responder: tx,
                },
            );
        } else {
            return ApprovalOutcome {
                allowed: false,
                note: None,
                auto_granted: false,
            };
        }

        let mut cleanup = PendingCleanupGuard {
            pending: Arc::clone(&self.pending),
            events: self.events.clone(),
            id,
            armed: true,
        };

        let _ = self
            .events
            .send(ApprovalEvent::Requested { approval: info });

        let outcome = tokio::time::timeout(self.timeout, rx).await;
        cleanup.armed = false;
        if let Ok(Ok(payload)) = outcome {
            if payload.decision == ApprovalDecision::ApproveSession {
                self.record_session_grant(actor, repo, tool);
            }
            ApprovalOutcome {
                allowed: payload.decision.is_allowed(),
                note: payload.note,
                auto_granted: false,
            }
        } else {
            if let Ok(mut guard) = self.pending.lock() {
                guard.remove(&id);
            }
            let _ = self.events.send(ApprovalEvent::Resolved {
                id,
                status: "expired".to_owned(),
            });
            ApprovalOutcome {
                allowed: false,
                note: Some("timed out waiting for local owner approval".to_owned()),
                auto_granted: false,
            }
        }
    }

    /// Resolves an in-flight approval request by `id` without an attached note.
    pub fn resolve(&self, id: Uuid, decision: ApprovalDecision) -> bool {
        self.resolve_with_note(id, decision, None)
    }

    /// Resolves an in-flight approval request by `id` with an optional owner feedback note.
    ///
    /// Returns `true` if a matching pending request was found and notified.
    pub fn resolve_with_note(
        &self,
        id: Uuid,
        decision: ApprovalDecision,
        note: Option<String>,
    ) -> bool {
        let removed = self
            .pending
            .lock()
            .ok()
            .and_then(|mut guard| guard.remove(&id));

        if let Some(entry) = removed {
            let clean_note = note
                .map(|s| s.trim().chars().take(MAX_NOTE_CHARS).collect::<String>())
                .filter(|s| !s.is_empty());
            let _ = entry.responder.send(ResolutionPayload {
                decision,
                note: clean_note,
            });
            let status = match decision {
                ApprovalDecision::Approve => "approved",
                ApprovalDecision::ApproveSession => "approved_session",
                ApprovalDecision::Deny => "denied",
            };
            let _ = self.events.send(ApprovalEvent::Resolved {
                id,
                status: status.to_owned(),
            });
            true
        } else {
            false
        }
    }

    /// Returns a snapshot of all currently pending approval requests ordered oldest-first.
    pub fn list_pending(&self) -> Vec<PendingApproval> {
        let Ok(guard) = self.pending.lock() else {
            return Vec::new();
        };
        let mut list: Vec<PendingApproval> = guard.values().map(|e| e.info.clone()).collect();
        list.sort_by_key(|a| a.created_at);
        list
    }

    /// Lists all active 15-minute scoped session grants (pruning expired entries).
    pub fn list_active_grants(&self) -> Vec<SessionApprovalGrant> {
        let Ok(mut guard) = self.grants.lock() else {
            return Vec::new();
        };
        let now = Utc::now();
        guard.retain(|g| g.expires_at > now);
        guard.clone()
    }

    /// Revokes an active 15-minute scoped session grant by `id`.
    pub fn revoke_grant(&self, id: Uuid) -> bool {
        self.grants.lock().is_ok_and(|mut guard| {
            let before = guard.len();
            guard.retain(|g| g.id != id);
            guard.len() != before
        })
    }

    /// Subscribes to live [`ApprovalEvent`] updates for SSE streaming.
    pub fn subscribe(&self) -> broadcast::Receiver<ApprovalEvent> {
        self.events.subscribe()
    }

    fn has_matching_grant(&self, actor: &str, repo: &str, tool: &str) -> bool {
        let Ok(mut guard) = self.grants.lock() else {
            return false;
        };
        let now = Utc::now();
        guard.retain(|g| g.expires_at > now);
        guard
            .iter()
            .any(|g| g.actor == actor && g.repo == repo && g.tool == tool)
    }

    fn record_session_grant(&self, actor: String, repo: String, tool: String) {
        let Ok(mut guard) = self.grants.lock() else {
            return;
        };
        let now = Utc::now();
        guard.retain(|g| {
            g.expires_at > now && !(g.actor == actor && g.repo == repo && g.tool == tool)
        });
        while guard.len() >= MAX_ACTIVE_GRANTS {
            guard.remove(0);
        }
        guard.push(SessionApprovalGrant {
            id: Uuid::new_v4(),
            actor,
            repo,
            tool,
            created_at: now,
            expires_at: now + chrono::Duration::minutes(SESSION_GRANT_TTL_MINUTES),
        });
    }
}

impl Default for ApprovalBroker {
    fn default() -> Self {
        Self::new(Duration::from_secs(120))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn approval_broker_resolves_approve_and_deny() {
        let broker = ApprovalBroker::new(Duration::from_secs(5));
        let broker_clone = broker.clone();

        let task = tokio::spawn(async move {
            broker_clone
                .request_approval(
                    "oauth:Claude".to_owned(),
                    "git_push".to_owned(),
                    "demo".to_owned(),
                    "origin main".to_owned(),
                )
                .await
        });

        tokio::time::sleep(Duration::from_millis(25)).await;
        let pending = broker.list_pending();
        assert_eq!(pending.len(), 1);
        assert!(broker.resolve(pending[0].id, ApprovalDecision::Approve));

        let decision = task.await;
        assert!(matches!(decision, Ok(ApprovalDecision::Approve)));
        assert!(broker.list_pending().is_empty());
    }

    #[tokio::test]
    async fn approval_broker_session_grant_and_denial_note() {
        let broker = ApprovalBroker::new(Duration::from_secs(5));
        let b1 = broker.clone();

        let first = tokio::spawn(async move {
            b1.request_approval_with_preview(
                "oauth:Gemini".to_owned(),
                "edit_file".to_owned(),
                "app".to_owned(),
                "src/main.rs".to_owned(),
                Some("--- a/src/main.rs\n+++ b/src/main.rs\n".to_owned()),
            )
            .await
        });

        tokio::time::sleep(Duration::from_millis(25)).await;
        let pending = broker.list_pending();
        assert_eq!(pending.len(), 1);
        assert!(pending[0].preview_diff.is_some());
        assert!(broker.resolve(pending[0].id, ApprovalDecision::ApproveSession));

        let out1 = first.await;
        assert!(out1.is_ok_and(|o| o.allowed && !o.auto_granted));
        assert_eq!(broker.list_active_grants().len(), 1);

        // Second call for same (actor, repo, tool) auto-approves instantly!
        let out2 = broker
            .request_approval_with_preview(
                "oauth:Gemini".to_owned(),
                "edit_file".to_owned(),
                "app".to_owned(),
                "src/lib.rs".to_owned(),
                None,
            )
            .await;
        assert!(out2.allowed && out2.auto_granted);

        // Revoking the grant requires interactive approval again, and denial notes propagate.
        let grant_id = broker.list_active_grants()[0].id;
        assert!(broker.revoke_grant(grant_id));

        let b2 = broker.clone();
        let denied = tokio::spawn(async move {
            b2.request_approval_with_preview(
                "oauth:Gemini".to_owned(),
                "edit_file".to_owned(),
                "app".to_owned(),
                "src/lib.rs".to_owned(),
                None,
            )
            .await
        });
        tokio::time::sleep(Duration::from_millis(25)).await;
        let p2 = broker.list_pending();
        assert_eq!(p2.len(), 1);
        assert!(broker.resolve_with_note(
            p2[0].id,
            ApprovalDecision::Deny,
            Some("Please add a unit test first".to_owned()),
        ));
        let out3 = denied.await;
        assert!(
            out3.is_ok_and(
                |o| !o.allowed && o.note.as_deref() == Some("Please add a unit test first")
            )
        );
    }

    #[tokio::test]
    async fn approval_broker_cleans_up_on_cancellation() {
        let broker = ApprovalBroker::new(Duration::from_secs(30));
        let broker_clone = broker.clone();

        let task = tokio::spawn(async move {
            broker_clone
                .request_approval(
                    "oauth:Gemini".to_owned(),
                    "write_file".to_owned(),
                    "demo".to_owned(),
                    "src/lib.rs".to_owned(),
                )
                .await
        });

        tokio::time::sleep(Duration::from_millis(25)).await;
        assert_eq!(broker.list_pending().len(), 1);

        task.abort();
        let _ = task.await;
        assert!(broker.list_pending().is_empty());
    }
}
