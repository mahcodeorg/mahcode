//! Restore persisted child-session cards alongside a parent history snapshot.

use mahcode_core::{SessionId, SessionStatus};
use mahcode_server::SessionRecord;
use mahcode_tui::App;

use super::{
    session_switch::{HistoryLoadKind, SessionHistorySnapshot},
    transcript_hydration::{populate_transcript_from_messages, reconcile_subagent_reports},
};

/// Applies durable parent history and its child catalog without erasing a
/// cached live parent turn that the daemon still reports as running.
pub(super) fn apply_history_snapshot(
    app: &mut App,
    session_id: SessionId,
    revision: u64,
    kind: HistoryLoadKind,
    snapshot: SessionHistorySnapshot,
) {
    let local_live_state =
        app.is_running || app.subagents.iter().any(|agent| agent.status == "running");
    let parent_is_terminal = snapshot
        .parent_status
        .is_some_and(|status| status != SessionStatus::Running);
    let apply_durable_history =
        parent_is_terminal || !local_live_state || snapshot.parent_status.is_none();

    match kind {
        HistoryLoadKind::SessionSwitch => {
            if apply_durable_history {
                populate_transcript_from_messages(app, snapshot.messages);
                if parent_is_terminal {
                    app.settle_session_view_from_history(session_id, revision);
                }
            }
            restore_child_summaries(app, session_id, snapshot.children);
            app.restore_queued_transcript(session_id);
        }
        HistoryLoadKind::PostSubscribeReconciliation => {
            if apply_durable_history {
                populate_transcript_from_messages(app, snapshot.messages);
                if parent_is_terminal {
                    app.settle_session_view_from_history(session_id, revision);
                }
            } else {
                reconcile_subagent_reports(app, &snapshot.messages);
            }
            restore_child_summaries(app, session_id, snapshot.children);
        }
    }
}

/// Restores child drawer entries and transcript cards from durable metadata.
pub(super) fn restore_child_summaries(
    app: &mut App,
    parent_id: SessionId,
    sessions: Vec<SessionRecord>,
) {
    for session in sessions
        .into_iter()
        .filter(|session| session.parent_session_id == Some(parent_id))
    {
        let status = match session.status {
            SessionStatus::Running => "running",
            SessionStatus::Faulted => "failed",
            SessionStatus::Idle | SessionStatus::Completed => "completed",
        };
        let elapsed = if status == "running" {
            chrono::Utc::now()
                .signed_duration_since(session.created_at)
                .to_std()
                .unwrap_or_default()
        } else {
            session
                .updated_at
                .signed_duration_since(session.created_at)
                .to_std()
                .unwrap_or_default()
        };
        app.restore_child_summary_with_metadata(
            session.id,
            session.agent,
            status.to_string(),
            session.title,
            session.selected_model,
            Some(elapsed),
        );
    }
}

#[cfg(test)]
#[path = "session_child_restore_tests.rs"]
mod tests;
