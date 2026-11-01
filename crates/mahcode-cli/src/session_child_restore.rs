//! Restore persisted child-session cards alongside a parent history snapshot.

use mahcode_core::{SessionId, SessionStatus};
use mahcode_server::{MessageRecord, SessionRecord};
use mahcode_tui::App;

use super::{
    session_switch::{HistoryLoadKind, SessionHistorySnapshot},
    transcript_hydration::{
        populate_transcript_from_messages_deferred_reports, reconcile_subagent_reports,
        reconcile_subagent_results,
    },
};

/// Rebuild startup history after the child catalog has been fetched so a
/// durable Running generation takes precedence over older parent reports.
pub(super) fn apply_initial_session_history(
    app: &mut App,
    session_id: SessionId,
    children: Option<Vec<SessionRecord>>,
    messages: Option<Vec<MessageRecord>>,
) {
    let running_children = children
        .as_ref()
        .map(|sessions| running_child_ids(sessions, session_id))
        .unwrap_or_default();
    // Hydration clears the transcript, so run it before restoring synthetic
    // catalog cards. The catalog can then associate each child ID with its
    // original spawn row (including legacy rows without a child ID).
    let reports = messages.map(|messages| {
        populate_transcript_from_messages_deferred_reports(app, messages, &running_children)
    });
    if let Some(children) = children {
        restore_child_summaries(app, session_id, children);
    }
    if let Some(reports) = reports {
        reconcile_subagent_results(app, reports, &running_children);
    }
}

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
            let running_children = running_child_ids(&snapshot.children, session_id);
            let reports = if apply_durable_history {
                let reports = populate_transcript_from_messages_deferred_reports(
                    app,
                    snapshot.messages,
                    &running_children,
                );
                if parent_is_terminal {
                    app.settle_session_view_from_history(session_id, revision);
                }
                Some(reports)
            } else {
                None
            };
            restore_child_summaries(app, session_id, snapshot.children);
            if let Some(reports) = reports {
                reconcile_subagent_results(app, reports, &running_children);
            }
            app.restore_queued_transcript(session_id);
        }
        HistoryLoadKind::PostSubscribeReconciliation => {
            let running_children = running_child_ids(&snapshot.children, session_id);
            if apply_durable_history {
                let reports = populate_transcript_from_messages_deferred_reports(
                    app,
                    snapshot.messages,
                    &running_children,
                );
                if parent_is_terminal {
                    app.settle_session_view_from_history(session_id, revision);
                }
                restore_child_summaries(app, session_id, snapshot.children);
                reconcile_subagent_results(app, reports, &running_children);
            } else {
                restore_child_summaries(app, session_id, snapshot.children);
                reconcile_subagent_reports(app, &snapshot.messages, &running_children);
            }
        }
    }
}

fn running_child_ids(
    sessions: &[SessionRecord],
    parent_id: SessionId,
) -> std::collections::HashSet<SessionId> {
    sessions
        .iter()
        .filter(|session| {
            session.parent_session_id == Some(parent_id) && session.status == SessionStatus::Running
        })
        .map(|session| session.id)
        .collect()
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
        app.restore_child_summary_with_status_timestamp(
            session.id,
            session.agent,
            status.to_string(),
            session.title,
            mahcode_tui::ChildSummaryMetadata {
                model_id: session.selected_model,
                elapsed: Some(elapsed),
                status_updated_at: Some(session.updated_at.timestamp_millis()),
            },
        );
    }
}

#[cfg(test)]
#[path = "session_child_restore_tests.rs"]
mod tests;
