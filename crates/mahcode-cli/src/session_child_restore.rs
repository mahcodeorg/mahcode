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

pub(super) fn apply_startup_history_result(
    app: &mut App,
    session_id: SessionId,
    children: Option<Vec<SessionRecord>>,
    result: Result<Vec<MessageRecord>, crate::error::CliError>,
) {
    let (messages, error) = match result {
        Ok(messages) => (Some(messages), None),
        Err(error) => (None, Some(error)),
    };
    apply_initial_session_history(app, session_id, children, messages);
    if let Some(error) = error {
        app.transcript
            .push(mahcode_tui::TranscriptItem::System(format!(
                "Failed to load session history: {error}. Retrying after connection."
            )));
    }
}

/// Rebuild startup history after the child catalog has been fetched so a
/// durable Running generation takes precedence over older parent reports.
pub(super) fn apply_initial_session_history(
    app: &mut App,
    session_id: SessionId,
    children: Option<Vec<SessionRecord>>,
    messages: Option<Vec<MessageRecord>>,
) {
    if let Some(status) = children
        .as_ref()
        .and_then(|sessions| sessions.iter().find(|session| session.id == session_id))
        .map(|session| session.status)
    {
        app.restore_parent_running_status(status == SessionStatus::Running);
    }
    let child_positions = children
        .as_ref()
        .zip(messages.as_ref())
        .map(|(children, messages)| child_transcript_positions(messages, children, session_id));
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
        restore_child_summaries(app, session_id, children, child_positions);
    }
    if let Some(reports) = reports {
        reconcile_subagent_results(app, reports, &running_children);
    }
}

/// Apply a completed fetch only if it is still the newest request for this view.
pub(super) fn apply_current_history_snapshot(
    app: &mut App,
    session_id: SessionId,
    revision: u64,
    request_sequence: u64,
    kind: HistoryLoadKind,
    snapshot: SessionHistorySnapshot,
) -> bool {
    if !app.is_current_session_view(session_id, revision)
        || !app.is_latest_history_request(request_sequence)
    {
        return false;
    }
    apply_history_snapshot(app, session_id, revision, kind, snapshot);
    true
}

/// Applies durable parent history and its child catalog without erasing a
/// cached live parent turn that the daemon still reports as running.
pub(super) fn apply_history_snapshot(
    app: &mut App,
    session_id: SessionId,
    revision: u64,
    kind: HistoryLoadKind,
    mut snapshot: SessionHistorySnapshot,
) {
    // A catalog-only child card is not a cached parent stream. In particular,
    // startup can restore that card before the parent history fetch succeeds.
    // Suppressing the subsequent reconciliation then hides the entire parent
    // transcript until the child finishes.
    let local_live_state = app.has_local_parent_turn();
    let parent_is_terminal = snapshot
        .parent_status
        .is_some_and(|status| status != SessionStatus::Running);
    let local_turn_finished = terminal_history_contains_local_turn(
        app.local_turn_message_id(),
        &snapshot.messages,
        snapshot.parent_status_changed_at,
    );
    let apply_durable_history = !local_live_state || (parent_is_terminal && local_turn_finished);

    // On reconnect a streamed parent message can arrive before this HTTP
    // snapshot even when no local turn was started. Keep the live version and
    // avoid duplicating a partially persisted copy of the same message.
    if apply_durable_history
        && !parent_is_terminal
        && let Some(pending_id) = app.pending_message_id()
    {
        snapshot.messages.retain(|message| message.id != pending_id);
    }
    if apply_durable_history {
        let pending_steer_ids = app.pending_steer_ids(session_id);
        snapshot
            .messages
            .retain(|message| !pending_steer_ids.contains(&message.id));
    }

    match kind {
        HistoryLoadKind::SessionSwitch => {
            let running_children = running_child_ids(&snapshot.children, session_id);
            let child_positions = apply_durable_history.then(|| {
                child_transcript_positions(&snapshot.messages, &snapshot.children, session_id)
            });
            let reports = if apply_durable_history {
                let reports = populate_transcript_from_messages_deferred_reports(
                    app,
                    snapshot.messages,
                    &running_children,
                );
                if !parent_is_terminal {
                    app.rebase_pending_after_history();
                }
                if parent_is_terminal {
                    app.settle_session_view_from_history(session_id, revision);
                }
                Some(reports)
            } else {
                None
            };
            restore_child_summaries(app, session_id, snapshot.children, child_positions);
            if let Some(reports) = reports {
                reconcile_subagent_results(app, reports, &running_children);
            }
            app.restore_queued_transcript(session_id);
        }
        HistoryLoadKind::PostSubscribeReconciliation => {
            let running_children = running_child_ids(&snapshot.children, session_id);
            if apply_durable_history {
                let child_positions =
                    child_transcript_positions(&snapshot.messages, &snapshot.children, session_id);
                let reports = populate_transcript_from_messages_deferred_reports(
                    app,
                    snapshot.messages,
                    &running_children,
                );
                if !parent_is_terminal {
                    app.rebase_pending_after_history();
                }
                if parent_is_terminal {
                    app.settle_session_view_from_history(session_id, revision);
                }
                restore_child_summaries(app, session_id, snapshot.children, Some(child_positions));
                reconcile_subagent_results(app, reports, &running_children);
                app.restore_queued_transcript(session_id);
            } else {
                restore_child_summaries(app, session_id, snapshot.children, None);
                reconcile_subagent_reports(app, &snapshot.messages, &running_children);
            }
        }
    }
    if apply_durable_history {
        app.restore_compaction_dividers(session_id);
    }
    if snapshot.parent_status == Some(SessionStatus::Running) && apply_durable_history {
        app.restore_parent_running_status(true);
    }
}

fn terminal_history_contains_local_turn(
    local_id: Option<mahcode_core::MessageId>,
    messages: &[MessageRecord],
    parent_status_changed_at: Option<chrono::DateTime<chrono::Utc>>,
) -> bool {
    match local_id {
        Some(id) => messages
            .iter()
            .find(|message| message.id == id)
            .is_some_and(|message| {
                parent_status_changed_at.is_some_and(|updated| updated > message.created_at)
            }),
        None => true,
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
    mut sessions: Vec<SessionRecord>,
    positions: Option<std::collections::HashMap<SessionId, usize>>,
) {
    sessions.sort_by_key(|left| left.created_at);
    let mut inserted_rows = 0;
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
        let transcript_index = positions
            .as_ref()
            .and_then(|positions| positions.get(&session.id))
            .map(|index| index.saturating_add(inserted_rows))
            .or_else(|| {
                (positions.is_some() && app.pending_message_id().is_some())
                    .then(|| app.transcript.items().len().saturating_sub(1))
            });
        let inserted = app.restore_child_summary_at_transcript_index(
            session.id,
            session.agent,
            status.to_string(),
            session.title,
            mahcode_tui::ChildSummaryMetadata {
                model_id: session.selected_model,
                elapsed: Some(elapsed),
                status_updated_at: Some(session.updated_at.timestamp_millis()),
            },
            transcript_index,
        );
        if inserted {
            inserted_rows += 1;
        }
    }
}

/// Maps each child's durable creation time to the number of transcript rows
/// already visible at that point. Hidden system/tool rows are excluded to
/// match `populate_transcript_from_messages_deferred_reports` exactly. Legacy
/// session rows stored whole seconds, so same-second messages are placed before
/// their synthetic card when the child's timestamp has no fractional part.
fn child_transcript_positions(
    messages: &[MessageRecord],
    children: &[SessionRecord],
    parent_id: SessionId,
) -> std::collections::HashMap<SessionId, usize> {
    use mahcode_core::Role;

    let visible_rows = messages
        .iter()
        .filter(|message| match message.role {
            Role::User => true,
            Role::Assistant => {
                !message.content.trim().is_empty()
                    || message
                        .thinking
                        .as_deref()
                        .is_some_and(|thinking| !thinking.trim().is_empty())
                    || !message.tool_calls.is_empty()
            }
            Role::System | Role::Tool => false,
        })
        .collect::<Vec<_>>();
    if visible_rows.is_empty() {
        return std::collections::HashMap::new();
    }

    children
        .iter()
        .filter(|child| child.parent_session_id == Some(parent_id))
        .map(|child| {
            let child_second = child.created_at.timestamp();
            let has_fractional_precision = child.created_at.timestamp_subsec_nanos() != 0;
            let index = visible_rows
                .iter()
                .filter(|message| {
                    message.created_at <= child.created_at
                        || (!has_fractional_precision
                            && message.created_at.timestamp() == child_second)
                })
                .count();
            (child.id, index)
        })
        .collect()
}

#[cfg(test)]
#[path = "session_compaction_divider_tests.rs"]
mod compaction_divider_tests;
#[cfg(test)]
#[path = "session_child_restore_tests.rs"]
mod tests;
