//! Shared "create a session, then send it a prompt" path used by the MCP
//! `create_session` / `send_message` tools and by automation runs, so every
//! launched session uses the same dispatch path for tool registration and
//! profile allowlists.

use mahcode_core::{MessageId, Session, SessionId, SessionStatus};

use crate::{AppState, ProjectRecord, ServerError, SessionRecord};

/// Parameters for [`create_session_in_project`].
pub(crate) struct NewSession<'a> {
    pub project: &'a ProjectRecord,
    pub agent: &'a str,
    pub title: Option<String>,
    pub model: Option<String>,
    pub ttl_seconds: Option<i64>,
    pub automation_id: Option<&'a str>,
    pub owner_session_id: Option<SessionId>,
    pub hidden: bool,
}

/// Insert an idle top-level session, store its model/TTL/automation tags and
/// publish `SessionCreated`.
pub(crate) fn create_session_in_project(
    state: &AppState,
    spec: NewSession<'_>,
) -> Result<SessionRecord, ServerError> {
    let mut session = Session::new(spec.agent, &spec.project.id, None);
    session.status = SessionStatus::Idle;
    session.title = spec.title;
    state.db.insert_session(&session)?;
    if let Some(model) = spec.model.as_deref() {
        let _ = state.db.update_session_selected_model(&session.id, Some(model));
    }
    if spec.ttl_seconds.is_some() {
        state.db.set_session_ttl(&session.id, spec.ttl_seconds)?;
    }
    if let Some(automation_id) = spec.automation_id {
        state.db.set_session_automation(&session.id, automation_id)?;
    }
    if let Some(owner_session_id) = spec.owner_session_id.as_ref() {
        state.db.set_session_owner(&session.id, Some(owner_session_id))?;
    }
    if spec.hidden {
        state.db.set_session_hidden(&session.id, true)?;
    }
    let record = state
        .db
        .get_session(&session.id)?
        .ok_or_else(|| ServerError::NotFoundSession(session.id.to_string()))?;
    let _ = state
        .event_bus
        .publish(mahcode_core::SystemEvent::SessionCreated { session_id: session.id });
    Ok(record)
}

/// Create an idle top-level session bound to `workspace` (sets `working_dir`,
/// `workspace_id`, and `workspaces.last_activity_at`).
pub(crate) fn create_session_in_workspace(
    state: &AppState,
    project: &ProjectRecord,
    workspace: &crate::db_workspaces::WorkspaceRecord,
    agent: &str,
    title: Option<String>,
    model: Option<String>,
) -> Result<SessionRecord, ServerError> {
    let record = create_session_in_project(
        state,
        NewSession {
            project,
            agent,
            title,
            model,
            ttl_seconds: None,
            automation_id: None,
            owner_session_id: None,
            hidden: false,
        },
    )?;
    state
        .db
        .update_session_working_dir(&record.id, Some(&workspace.path))?;
    state
        .db
        .assign_session_to_workspace(&record.id, &workspace.id)?;
    let _ = state.db.lock().execute(
        "UPDATE workspaces SET last_activity_at = ?1 WHERE id = ?2",
        rusqlite::params![
            chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
            workspace.id
        ],
    );
    state
        .db
        .get_session(&record.id)?
        .ok_or_else(|| ServerError::NotFoundSession(record.id.to_string()))
}

/// Start an agent turn for `content` in the background (fire-and-forget).
/// Returns the stable id of the persisted user message.
pub(crate) fn spawn_user_turn(
    state: &AppState,
    session_id: SessionId,
    content: String,
    model: Option<String>,
) -> (MessageId, tokio::task::JoinHandle<()>) {
    let message_id = MessageId::new();
    // Take the queue ticket now, not inside the task: a stop issued right
    // after this call must discard the turn even if the task has not started.
    let ticket = crate::turn_queue::QueuedTurn::enter(&state.db, session_id);
    let handle = spawn_user_turn_with_ticket(state, session_id, message_id, content, model, ticket);
    (message_id, handle)
}

/// [`spawn_user_turn`] with a caller-chosen stable message id and a queue
/// ticket taken earlier (for example when a steer was handed to a running
/// turn): a stop since `ticket` was taken discards the turn.
pub(crate) fn spawn_user_turn_with_ticket(
    state: &AppState,
    session_id: SessionId,
    message_id: MessageId,
    content: String,
    model: Option<String>,
    ticket: crate::turn_queue::QueuedTurn,
) -> tokio::task::JoinHandle<()> {
    let state = state.clone();
    tokio::spawn(async move {
        crate::turn_queue::dispatch_turn_queued(
            state,
            session_id,
            vec![(content, Some(message_id))],
            model,
            None,
            None,
            ticket,
        )
        .await;
    })
}
