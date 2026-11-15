//! Persistence contract for child-agent sessions and completion reports.

use mahcode_core::{Message, Session, SessionId, SessionStatus};

/// Durable report emitted when a background child session finishes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BackgroundSubagentResult {
    /// Parent session that should receive the report.
    pub parent_session_id: SessionId,
    /// Completed child session.
    pub child_session_id: SessionId,
    /// Profile name used for the child.
    pub agent: String,
    /// Whether the child completed successfully.
    pub success: bool,
    /// Final child output or a safe failure summary. Treat this as untrusted.
    pub summary: String,
}

/// Persistence boundary for child sessions and background reports.
///
/// Implementations should make storing the same child result idempotent so a
/// retried completion cannot create duplicate parent inbox entries.
pub trait BackgroundSubagentResultSink: Send + Sync {
    /// Persist child-session metadata before its runner starts.
    fn store_child_session(
        &self,
        _session: &Session,
        _selected_model: Option<&str>,
    ) -> Result<(), String> {
        Ok(())
    }

    /// Persist metadata and the initial task before execution begins.
    /// Legacy sinks can implement only `store_child_session`.
    fn store_child_session_with_prompt(
        &self,
        session: &Session,
        selected_model: Option<&str>,
        _initial_prompt: &str,
    ) -> Result<(), String> {
        self.store_child_session(session, selected_model)
    }

    /// Persist the complete child transcript after its runner finishes.
    fn store_child_transcript(
        &self,
        _child_session_id: SessionId,
        _messages: &[Message],
    ) -> Result<(), String> {
        Ok(())
    }

    /// Persist checkpoint anchors before a compacted child resumes. The default
    /// implementation delegates to transcript persistence for legacy sinks.
    fn store_child_checkpoint(
        &self,
        child_session_id: SessionId,
        messages: &[Message],
    ) -> Result<(), String> {
        self.store_child_transcript(child_session_id, messages)
    }

    /// Update the durable lifecycle status after a child runner finishes.
    fn complete_child_session(
        &self,
        _child_session_id: SessionId,
        _status: SessionStatus,
    ) -> Result<(), String> {
        Ok(())
    }

    /// Update the durable lifecycle status and, when known, the run outcome
    /// label (`"cancelled"` for a user stop). Legacy sinks only store status.
    fn complete_child_session_with_outcome(
        &self,
        child_session_id: SessionId,
        status: SessionStatus,
        _outcome: Option<&str>,
    ) -> Result<(), String> {
        self.complete_child_session(child_session_id, status)
    }

    /// Durably store a completed child report for later parent delivery.
    fn store(&self, result: BackgroundSubagentResult) -> Result<(), String>;
}

/// Durable status and outcome label for a finished child run. A cancelled
/// child is stopped, not broken: it becomes `Idle` with outcome `cancelled`
/// so status reports show `cancelled` instead of `faulted`.
pub(crate) fn child_terminal_status(
    success: bool,
    cancelled: bool,
) -> (SessionStatus, Option<&'static str>) {
    if success {
        (SessionStatus::Completed, Some("completed"))
    } else if cancelled {
        (SessionStatus::Idle, Some("cancelled"))
    } else {
        (SessionStatus::Faulted, Some("failed"))
    }
}
