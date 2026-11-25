use chrono::{DateTime, Utc};
use mahcode_core::{QuestionOption, SessionId, SessionStatus, SystemEvent};

use crate::{AppState, ServerError, SessionRecord};

use super::{AgentCounts, AgentStatus, PendingQuestion, SessionStatusReport};

pub(crate) fn status_snapshot(
    state: &AppState,
    session_id: SessionId,
) -> Result<SessionStatusReport, ServerError> {
    let session = state
        .db
        .get_session(&session_id)?
        .ok_or_else(|| ServerError::NotFoundSession(session_id.to_string()))?;
    build_status_report(state, session)
}

pub(super) fn build_status_report(
    state: &AppState,
    session: SessionRecord,
) -> Result<SessionStatusReport, ServerError> {
    let tree = session_tree(state, session.id)?;
    let main_dispatching = state.db.turn_lock(session.id).try_lock().is_err();
    let manually_stopped = state.db.stop_latch_source(&session.id)?
        == Some(crate::db::SessionStopSource::ManualUser);
    let pending_reaction = !manually_stopped
        && state.db.has_pending_reaction_for_tree(
            &tree.iter().map(|item| item.id).collect::<Vec<_>>(),
        )?;
    let watchdog_processing = state.db.watchdog_processing(&session.id)?;
    let processing = main_dispatching
        || pending_reaction
        || watchdog_processing
        || tree
            .iter()
            .any(|item| item.status == SessionStatus::Running);
    let activity = state.db.session_activity_summary(&session.id)?;
    let pending_question = state
        .db
        .pending_question_call(&session.id)?
        .map(|call| question_from_pending_call(session.id, call))
        .transpose()?;
    let status = if pending_question.is_some()
        || session.last_outcome.as_deref() == Some("input_required")
    {
        "input_required"
    } else if processing {
        "running"
    } else if !activity.has_user_message && tree.len() == 1 {
        "idle"
    } else {
        match session.last_outcome.as_deref() {
            Some("cancelled") => "cancelled",
            Some("failed") => "failed",
            _ if session.status == SessionStatus::Faulted => "failed",
            _ => "completed",
        }
    };
    let mut last_run_at = None;
    for item in &tree {
        if let Some(timestamp) = state.db.session_activity_summary(&item.id)?.last_user_at {
            last_run_at =
                Some(last_run_at.map_or(timestamp, |latest: DateTime<Utc>| latest.max(timestamp)));
        }
    }
    let active_subagents = tree
        .iter()
        .skip(1)
        .filter(|item| item.status == SessionStatus::Running)
        .count();
    let main_active = usize::from(main_dispatching || session.status == SessionStatus::Running);
    let root_id = session.id;
    let error = if status == "failed" {
        state.db.get_session_last_error(&root_id)?
    } else {
        None
    };
    Ok(SessionStatusReport {
        session,
        status,
        processing,
        agents: AgentCounts {
            total: tree.len(),
            active: main_active + active_subagents,
            subagents: tree.len().saturating_sub(1),
            active_subagents,
            details: tree
                .iter()
                .map(|item| AgentStatus {
                    session_id: item.id,
                    parent_session_id: item.parent_session_id,
                    agent: item.agent.clone(),
                    status: agent_status(
                        item,
                        item.id == root_id,
                        main_dispatching,
                        pending_question.is_some(),
                    ),
                    last_outcome: item.last_outcome.clone(),
                })
                .collect(),
        },
        last_run_at,
        result: activity.latest_result,
        error,
        question: pending_question,
        migration: crate::migration_state::active_migration(state, &root_id),
    })
}

fn agent_status(
    session: &SessionRecord,
    is_root: bool,
    main_dispatching: bool,
    input_required: bool,
) -> &'static str {
    if is_root && input_required {
        "input_required"
    } else if session.status == SessionStatus::Running || is_root && main_dispatching {
        "running"
    } else if session.last_outcome.as_deref() == Some("cancelled") {
        "cancelled"
    } else if session.status == SessionStatus::Faulted
        || session.last_outcome.as_deref() == Some("failed")
    {
        "failed"
    } else if session.status == SessionStatus::Completed
        || session.last_outcome.as_deref() == Some("completed")
    {
        "completed"
    } else {
        "idle"
    }
}

fn question_from_pending_call(
    session_id: SessionId,
    call: crate::ToolCallRecord,
) -> Result<PendingQuestion, ServerError> {
    let event = crate::dispatch::event_from_pending_question(session_id, call)
        .map_err(ServerError::BadRequest)?;
    let SystemEvent::QuestionRequested {
        message_id,
        call_id,
        question,
        options,
        multi,
        ..
    } = event
    else {
        unreachable!("pending question conversion returns QuestionRequested")
    };
    Ok(PendingQuestion {
        message_id,
        call_id,
        question,
        options: options
            .into_iter()
            .map(|option| QuestionOption {
                label: option.label,
                description: option.description,
                recommended: option.recommended,
            })
            .collect(),
        multi,
    })
}

pub(super) fn session_tree(
    state: &AppState,
    root: SessionId,
) -> Result<Vec<SessionRecord>, ServerError> {
    let result = state.db.list_session_tree(&root)?;
    if result.is_empty() {
        return Err(ServerError::NotFoundSession(root.to_string()));
    }
    Ok(result)
}
