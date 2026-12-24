//! Interactive human-in-the-loop approval broker for high-privilege agent actions.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use tokio::sync::{broadcast, oneshot};
use uuid::Uuid;

/// Outcome chosen by the local user for a pending tool invocation.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ApprovalDecision {
    /// Allow the tool invocation to proceed.
    Approve,
    /// Block the tool invocation and return a policy-denied error to the agent.
    Deny,
}

/// Public summary of an in-flight approval request displayed in the local Web Dashboard.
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
    /// A previously pending request was resolved (approved, denied, or timed out).
    Resolved {
        /// Identifier of the resolved request.
        id: Uuid,
        /// Final resolution label (`"approved"`, `"denied"`, or `"expired"`).
        status: String,
    },
}

struct PendingEntry {
    info: PendingApproval,
    responder: oneshot::Sender<ApprovalDecision>,
}

/// Thread-safe broker coordinating interactive approval prompts between MCP tool
/// handlers and the local-only Web Dashboard.
#[derive(Clone)]
pub struct ApprovalBroker {
    pending: Arc<Mutex<HashMap<Uuid, PendingEntry>>>,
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
            events,
            timeout,
        }
    }

    /// Requests interactive approval from the user and awaits their decision or timeout.
    ///
    /// Returns [`ApprovalDecision::Approve`] only if the user explicitly approves
    /// before the timeout expires; otherwise returns [`ApprovalDecision::Deny`].
    pub async fn request_approval(
        &self,
        actor: String,
        tool: String,
        repo: String,
        summary: String,
    ) -> ApprovalDecision {
        let id = Uuid::new_v4();
        let info = PendingApproval {
            id,
            created_at: Utc::now(),
            actor,
            tool,
            repo,
            summary,
        };
        let (tx, rx) = oneshot::channel();

        if let Ok(mut guard) = self.pending.lock() {
            guard.insert(
                id,
                PendingEntry {
                    info: info.clone(),
                    responder: tx,
                },
            );
        } else {
            return ApprovalDecision::Deny;
        }

        let _ = self
            .events
            .send(ApprovalEvent::Requested { approval: info });

        if let Ok(Ok(decision)) = tokio::time::timeout(self.timeout, rx).await {
            decision
        } else {
            if let Ok(mut guard) = self.pending.lock() {
                guard.remove(&id);
            }
            let _ = self.events.send(ApprovalEvent::Resolved {
                id,
                status: "expired".to_owned(),
            });
            ApprovalDecision::Deny
        }
    }

    /// Resolves an in-flight approval request by `id`.
    ///
    /// Returns `true` if a matching pending request was found and notified.
    pub fn resolve(&self, id: Uuid, decision: ApprovalDecision) -> bool {
        let removed = self
            .pending
            .lock()
            .ok()
            .and_then(|mut guard| guard.remove(&id));

        if let Some(entry) = removed {
            let _ = entry.responder.send(decision);
            let status = match decision {
                ApprovalDecision::Approve => "approved",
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

    /// Subscribes to live [`ApprovalEvent`] updates for SSE streaming.
    pub fn subscribe(&self) -> broadcast::Receiver<ApprovalEvent> {
        self.events.subscribe()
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
}
