//! Live audit trail and broadcast event bus for monitoring agent actions.

use std::collections::VecDeque;
use std::sync::{Arc, RwLock};

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use tokio::sync::broadcast;
use uuid::Uuid;

/// Outcome of an audited agent action or authentication event.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum AuditOutcome {
    /// The operation completed successfully.
    Success,
    /// The operation was blocked by authentication or permission policy.
    Denied,
    /// The operation failed with a runtime or tool error.
    Error,
}

/// A single structured audit entry recorded whenever an agent invokes a tool,
/// reads a resource, or authenticates.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuditEvent {
    /// Unique identifier for this audit event.
    pub id: Uuid,
    /// UTC timestamp when the action finished.
    pub timestamp: DateTime<Utc>,
    /// Client or session identifier that initiated the action.
    pub actor: String,
    /// Tool name, resource URI, or auth action (e.g. `edit_file`, `oauth_approve`).
    pub action: String,
    /// Target repository alias, if applicable.
    pub repo: Option<String>,
    /// Short, human-readable summary of arguments or result.
    pub summary: String,
    /// Execution duration in milliseconds.
    pub duration_ms: u64,
    /// Final outcome of the operation.
    pub outcome: AuditOutcome,
    /// Optional 1-click revert checkpoint ID captured prior to a file mutation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub revert_id: Option<Uuid>,
}

/// Thread-safe, ring-buffered audit log with real-time broadcast streaming
/// for the local Web Dashboard.
#[derive(Debug, Clone)]
pub struct AuditLog {
    inner: Arc<RwLock<VecDeque<AuditEvent>>>,
    capacity: usize,
    sender: broadcast::Sender<AuditEvent>,
}

impl AuditLog {
    /// Creates a new [`AuditLog`] retaining up to `capacity` recent events in memory.
    pub fn new(capacity: usize) -> Self {
        let bounded_capacity = capacity.max(16);
        let (sender, _) = broadcast::channel(256);
        Self {
            inner: Arc::new(RwLock::new(VecDeque::with_capacity(bounded_capacity))),
            capacity: bounded_capacity,
            sender,
        }
    }

    /// Records a new audit event and broadcasts it to any live subscribers.
    pub fn record(&self, event: AuditEvent) {
        if let Ok(mut guard) = self.inner.write() {
            if guard.len() >= self.capacity {
                guard.pop_front();
            }
            guard.push_back(event.clone());
        }
        let _ = self.sender.send(event);
    }

    /// Returns a snapshot of recent audit events ordered newest-first.
    pub fn recent(&self, limit: usize) -> Vec<AuditEvent> {
        let Ok(guard) = self.inner.read() else {
            return Vec::new();
        };
        guard.iter().rev().take(limit).cloned().collect()
    }

    /// Subscribes to live [`AuditEvent`] updates.
    pub fn subscribe(&self) -> broadcast::Receiver<AuditEvent> {
        self.sender.subscribe()
    }
}

impl Default for AuditLog {
    fn default() -> Self {
        Self::new(500)
    }
}
