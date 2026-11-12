//! Versioned session API for external application clients.

use std::str::FromStr;
use std::time::Duration;

use axum::extract::{Path as AxumPath, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::Json;
use chrono::{DateTime, Utc};
use mahcode_core::{MessageId, QuestionOption, Session, SessionId, SessionStatus, SystemEvent};
use serde::{Deserialize, Serialize};

use crate::dispatch::dispatch_turn_locked;
use crate::routes::parse_session_id;
use crate::{AppState, ServerError, SessionRecord};

#[path = "routes_session_api_helpers.rs"]
mod helpers;
#[path = "routes_session_api_status.rs"]
pub(crate) mod status;
use helpers::{get_or_create_project, resolve_directory, resolve_requested_model};
use status::{build_status_report, session_tree};
pub(crate) use status::status_snapshot;

const START_ACK_TIMEOUT: Duration = Duration::from_secs(90);
const DEFAULT_WAIT_MS: u64 = 60_000;
const MAX_WAIT_MS: u64 = 600_000;
const STATUS_POLL_INTERVAL: Duration = Duration::from_millis(250);

#[derive(Debug, Deserialize)]
pub struct CreateSessionRequest {
    #[serde(default)]
    pub directory: Option<String>,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub agent: Option<String>,
}

#[derive(Debug, Deserialize, Default)]
pub struct SessionSearch {
    #[serde(default)]
    pub search: Option<String>,
    #[serde(default)]
    pub directory: Option<String>,
    #[serde(default)]
    pub status: Option<String>,
    #[serde(default)]
    pub limit: Option<usize>,
    #[serde(default)]
    pub offset: Option<usize>,
}

#[derive(Debug, Deserialize)]
pub struct SendMessageRequest {
    pub content: String,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub message_id: Option<MessageId>,
}

#[derive(Debug, Deserialize)]
pub struct AnswerQuestionRequest {
    pub message_id: MessageId,
    pub call_id: String,
    pub answer: String,
}

#[derive(Debug, Deserialize)]
pub struct WaitQuery {
    #[serde(default)]
    pub timeout: Option<u64>,
    #[serde(default)]
    pub timeout_ms: Option<u64>,
}

#[derive(Debug, Serialize)]
pub struct AgentCounts {
    /// Includes the requested session's main agent.
    pub total: usize,
    /// Includes the main agent when it is currently running.
    pub active: usize,
    pub subagents: usize,
    pub active_subagents: usize,
    pub details: Vec<AgentStatus>,
}

#[derive(Debug, Serialize)]
pub struct AgentStatus {
    pub session_id: SessionId,
    pub parent_session_id: Option<SessionId>,
    pub agent: String,
    pub status: &'static str,
    pub last_outcome: Option<String>,
}

/// API-facing status projection; the legacy UI's `idle` status remains intact.
#[derive(Debug, Serialize)]
pub struct SessionStatusReport {
    pub session: SessionRecord,
    pub status: &'static str,
    pub processing: bool,
    pub agents: AgentCounts,
    pub last_run_at: Option<DateTime<Utc>>,
    /// Most recent non-empty assistant response in the main session.
    pub result: Option<String>,
    /// Outstanding structured question that requires an explicit answer.
    pub question: Option<PendingQuestion>,
}

#[derive(Debug, Serialize)]
pub struct PendingQuestion {
    pub message_id: MessageId,
    pub call_id: String,
    pub question: String,
    pub options: Vec<QuestionOption>,
    pub multi: bool,
}

#[derive(Debug, Serialize)]
pub struct MessageAcceptedResponse {
    pub session_id: SessionId,
    pub message_id: MessageId,
    /// `running` means dispatch reached the point where the runner is active;
    /// `starting` means the message was accepted but the startup window elapsed.
    pub status: &'static str,
}

#[derive(Debug, Serialize)]
pub struct QuestionAnsweredResponse {
    pub session_id: SessionId,
    pub message_id: MessageId,
    pub call_id: String,
    pub status: &'static str,
}

#[derive(Debug, Serialize)]
pub struct WaitResponse {
    #[serde(flatten)]
    pub report: SessionStatusReport,
    pub timed_out: bool,
}

#[derive(Debug, Serialize)]
pub struct DeleteSessionResponse {
    pub deleted: bool,
    pub session_id: SessionId,
    pub deleted_sessions: usize,
}

pub async fn create_session(
    State(state): State<AppState>,
    Json(payload): Json<CreateSessionRequest>,
) -> Result<(StatusCode, Json<SessionStatusReport>), ServerError> {
    let explicitly_selected_model = payload
        .model
        .as_deref()
        .is_some_and(|model| !model.trim().is_empty());
    let model = resolve_requested_model(&state, payload.model.as_deref())?;
    let directory = resolve_directory(payload.directory.as_deref())?;
    let project = get_or_create_project(&state, &directory)?;
    let mut session = Session::new(
        payload.agent.as_deref().unwrap_or("Code"),
        &project.id,
        None,
    );
    session.status = SessionStatus::Idle;
    state.db.insert_session(&session)?;
    if explicitly_selected_model {
        state
            .db
            .update_session_selected_model(&session.id, Some(&model))?;
    } else {
        state
            .db
            .update_session_inherited_model(&session.id, &model)?;
    }
    let record = state
        .db
        .get_session(&session.id)?
        .expect("inserted session should be readable");
    let _ = state.event_bus.publish(SystemEvent::SessionCreated {
        session_id: session.id,
    });
    let report = build_status_report(&state, record)?;
    Ok((StatusCode::CREATED, Json(report)))
}

pub async fn list_sessions(
    State(state): State<AppState>,
    Query(query): Query<SessionSearch>,
) -> Result<Json<Vec<SessionStatusReport>>, ServerError> {
    let search = query.search.as_deref().map(str::to_lowercase);
    let directory_filter = query.directory.as_deref().map(|s| s.to_lowercase());
    let status_filter = query.status.as_deref();
    let limit = query.limit.unwrap_or(50).clamp(1, 200);
    let offset = query.offset.unwrap_or(0).min(i64::MAX as usize);
    let mut reports = Vec::new();
    if status_filter.is_none() {
        let sessions = state.db.search_sessions(
            search.as_deref(),
            directory_filter.as_deref(),
            limit,
            offset,
        )?;
        for session in sessions {
            reports.push(build_status_report(&state, session)?);
        }
    } else {
        let mut database_offset = 0;
        let mut skipped_matches = 0;
        loop {
            let sessions = state.db.search_sessions(
                search.as_deref(),
                directory_filter.as_deref(),
                200,
                database_offset,
            )?;
            if sessions.is_empty() {
                break;
            }
            let page_len = sessions.len();
            for session in sessions {
                let report = build_status_report(&state, session)?;
                if report.status != status_filter.unwrap_or_default() {
                    continue;
                }
                if skipped_matches < offset {
                    skipped_matches += 1;
                    continue;
                }
                reports.push(report);
                if reports.len() == limit {
                    break;
                }
            }
            if reports.len() == limit || page_len < 200 {
                break;
            }
            database_offset += page_len;
        }
    }
    Ok(Json(reports))
}

pub async fn get_session(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
) -> Result<Json<SessionStatusReport>, ServerError> {
    let session_id = parse_session_id(&id)?;
    let session = state
        .db
        .get_session(&session_id)?
        .ok_or_else(|| ServerError::NotFoundSession(id))?;
    Ok(Json(build_status_report(&state, session)?))
}

pub async fn send_message(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
    headers: HeaderMap,
    Json(payload): Json<SendMessageRequest>,
) -> Result<(StatusCode, Json<MessageAcceptedResponse>), ServerError> {
    if payload.content.trim().is_empty() {
        return Err(ServerError::BadRequest(
            "message content must not be empty".into(),
        ));
    }
    let session_id = parse_session_id(&id)?;
    let session = state
        .db
        .get_session(&session_id)?
        .ok_or_else(|| ServerError::NotFoundSession(id.clone()))?;
    if session.parent_session_id.is_some() {
        return Err(ServerError::ChildSessionViewOnly(id));
    }
    let header_message_id = headers
        .get("idempotency-key")
        .map(|value| {
            value
                .to_str()
                .map_err(|_| ServerError::BadRequest("Idempotency-Key must be a UUID".into()))
                .and_then(|value| {
                    MessageId::from_str(value).map_err(|_| {
                        ServerError::BadRequest("Idempotency-Key must be a UUID".into())
                    })
                })
        })
        .transpose()?;
    if payload.message_id.is_some()
        && header_message_id.is_some()
        && payload.message_id != header_message_id
    {
        return Err(ServerError::IdempotencyConflict(
            "body message_id and Idempotency-Key disagree".into(),
        ));
    }
    let message_id = payload
        .message_id
        .or(header_message_id)
        .unwrap_or_else(MessageId::new);
    if state
        .db
        .check_api_message_request(&session_id, message_id, &payload.content)?
    {
        return accepted_existing_message(&state, session_id, message_id);
    }
    if state.db.pending_question_call(&session_id)?.is_some() {
        return Err(ServerError::PendingQuestion(session_id.to_string()));
    }
    let lock = state.db.turn_lock(session_id);
    let guard = match lock.try_lock_owned() {
        Ok(guard) => guard,
        Err(_)
            if state
                .db
                .check_api_message_request(&session_id, message_id, &payload.content)? =>
        {
            return accepted_existing_message(&state, session_id, message_id);
        }
        Err(_) => return Err(ServerError::SessionBusy(id.clone())),
    };
    let report = status_snapshot(&state, session_id)?;
    let tree = session_tree(&state, session_id)?;
    let manually_stopped = state.db.stop_latch_source(&session_id)?
        == Some(crate::db::SessionStopSource::ManualUser);
    let pending_reaction = !manually_stopped
        && state.db.has_pending_reaction_for_tree(
            &tree.iter().map(|item| item.id).collect::<Vec<_>>(),
        )?;
    if session.status == SessionStatus::Running
        || report.agents.active_subagents > 0
        || pending_reaction
    {
        return Err(ServerError::SessionBusy(id));
    }
    let explicitly_selected_model = payload
        .model
        .as_deref()
        .is_some_and(|model| !model.trim().is_empty());
    let model = resolve_requested_model(
        &state,
        payload
            .model
            .as_deref()
            .or(session.selected_model.as_deref()),
    )?;
    if explicitly_selected_model {
        state
            .db
            .update_session_selected_model(&session_id, Some(&model))?;
    } else {
        state
            .db
            .update_session_inherited_model(&session_id, &model)?;
    }
    if !state
        .db
        .reserve_api_message_request(&session_id, message_id, &payload.content)?
    {
        return accepted_existing_message(&state, session_id, message_id);
    }
    let mut events = state.event_bus.subscribe();
    let dispatch_state = state.clone();
    tokio::spawn(async move {
        let _guard = guard;
        dispatch_turn_locked(
            dispatch_state,
            session_id,
            vec![(payload.content, Some(message_id))],
            Some(model),
            None,
            None,
        )
        .await;
    });

    let deadline = tokio::time::Instant::now() + START_ACK_TIMEOUT;
    let started = loop {
        let report = status_snapshot(&state, session_id)?;
        if report.session.status == SessionStatus::Running {
            break true;
        }
        let now = tokio::time::Instant::now();
        if now >= deadline {
            break false;
        }
        let wait_for = (deadline - now).min(STATUS_POLL_INTERVAL);
        match tokio::time::timeout(wait_for, events.recv()).await {
            Ok(Ok(SystemEvent::SessionStatusChanged {
                session_id: event_session_id,
                status: SessionStatus::Running,
            })) if event_session_id == session_id => break true,
            Ok(Ok(SystemEvent::SessionStatusChanged {
                session_id: event_session_id,
                status: SessionStatus::Faulted,
            })) if event_session_id == session_id => {
                return Err(ServerError::SessionStartFailed(format!(
                    "{session_id}; inspect its messages for the failure"
                )));
            }
            Ok(Ok(_)) | Ok(Err(tokio::sync::broadcast::error::RecvError::Lagged(_))) => {}
            Ok(Err(tokio::sync::broadcast::error::RecvError::Closed)) | Err(_) => {}
        }
    };
    let status = if started {
        match status_snapshot(&state, session_id)?.session.status {
            SessionStatus::Running => "running",
            SessionStatus::Idle => "running",
            SessionStatus::Completed => "completed",
            SessionStatus::Faulted => "failed",
        }
    } else {
        "starting"
    };
    let response = MessageAcceptedResponse {
        session_id,
        message_id,
        status,
    };
    Ok((
        if started {
            StatusCode::ACCEPTED
        } else {
            StatusCode::GATEWAY_TIMEOUT
        },
        Json(response),
    ))
}

fn accepted_existing_message(
    state: &AppState,
    session_id: SessionId,
    message_id: MessageId,
) -> Result<(StatusCode, Json<MessageAcceptedResponse>), ServerError> {
    let status = status_snapshot(state, session_id)?.status;
    Ok((
        StatusCode::ACCEPTED,
        Json(MessageAcceptedResponse {
            session_id,
            message_id,
            status,
        }),
    ))
}

pub async fn answer_question(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
    Json(payload): Json<AnswerQuestionRequest>,
) -> Result<(StatusCode, Json<QuestionAnsweredResponse>), ServerError> {
    if payload.answer.trim().is_empty() {
        return Err(ServerError::BadRequest(
            "question answer must not be empty".into(),
        ));
    }
    let session_id = parse_session_id(&id)?;
    let session = state
        .db
        .get_session(&session_id)?
        .ok_or_else(|| ServerError::NotFoundSession(id.clone()))?;
    if session.parent_session_id.is_some() {
        return Err(ServerError::ChildSessionViewOnly(id));
    }
    let pending = state
        .db
        .pending_question_call(&session_id)?
        .ok_or_else(|| ServerError::PendingQuestion("no question is awaiting an answer".into()))?;
    let event = crate::dispatch::event_from_pending_question(session_id, pending)
        .map_err(ServerError::BadRequest)?;
    let SystemEvent::QuestionRequested {
        message_id,
        call_id,
        ..
    } = event
    else {
        unreachable!("pending question conversion returns QuestionRequested")
    };
    if message_id != payload.message_id || call_id != payload.call_id {
        return Err(ServerError::PendingQuestion(
            "answer identifiers do not match the current question".into(),
        ));
    }
    let guard = state
        .db
        .turn_lock(session_id)
        .try_lock_owned()
        .map_err(|_| ServerError::SessionBusy(session_id.to_string()))?;
    let mut events = state.event_bus.subscribe();
    let dispatch_state = state.clone();
    let answer = payload.answer;
    let event_call_id = payload.call_id.clone();
    tokio::spawn(async move {
        let _guard = guard;
        crate::dispatch::dispatch_answer_question_locked(
            dispatch_state,
            session_id,
            payload.message_id,
            payload.call_id,
            answer,
        )
        .await;
    });
    let deadline = tokio::time::Instant::now() + START_ACK_TIMEOUT;
    let started = loop {
        if status_snapshot(&state, session_id)?.session.status == SessionStatus::Running {
            break true;
        }
        let now = tokio::time::Instant::now();
        if now >= deadline {
            break false;
        }
        let wait_for = (deadline - now).min(STATUS_POLL_INTERVAL);
        match tokio::time::timeout(wait_for, events.recv()).await {
            Ok(Ok(SystemEvent::SessionStatusChanged {
                session_id: event_session_id,
                status: SessionStatus::Running,
            })) if event_session_id == session_id => break true,
            Ok(Ok(SystemEvent::SessionStatusChanged {
                session_id: event_session_id,
                status: SessionStatus::Faulted,
            })) if event_session_id == session_id => {
                return Err(ServerError::SessionStartFailed(format!(
                    "{session_id}; inspect its messages for the failure"
                )));
            }
            Ok(Ok(_)) | Ok(Err(tokio::sync::broadcast::error::RecvError::Lagged(_))) => {}
            Ok(Err(tokio::sync::broadcast::error::RecvError::Closed)) | Err(_) => {}
        }
    };
    let status = if started { "running" } else { "starting" };
    Ok((
        if started {
            StatusCode::ACCEPTED
        } else {
            StatusCode::GATEWAY_TIMEOUT
        },
        Json(QuestionAnsweredResponse {
            session_id,
            message_id,
            call_id: event_call_id,
            status,
        }),
    ))
}

pub async fn wait_for_session(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
    Query(query): Query<WaitQuery>,
) -> Result<Json<WaitResponse>, ServerError> {
    let session_id = parse_session_id(&id)?;
    if state.db.get_session(&session_id)?.is_none() {
        return Err(ServerError::NotFoundSession(id));
    }
    let requested_timeout = query
        .timeout_ms
        .or_else(|| query.timeout.map(|s| s.saturating_mul(1000)))
        .unwrap_or(DEFAULT_WAIT_MS);
    let timeout_ms = requested_timeout.min(MAX_WAIT_MS);
    let deadline = tokio::time::Instant::now() + Duration::from_millis(timeout_ms);
    let mut events = state.event_bus.subscribe();
    loop {
        let report = status_snapshot(&state, session_id)?;
        if !report.processing || report.question.is_some() {
            return Ok(Json(WaitResponse {
                report,
                timed_out: false,
            }));
        }
        let now = tokio::time::Instant::now();
        if now >= deadline {
            return Ok(Json(WaitResponse {
                report,
                timed_out: true,
            }));
        }
        let wait_for = (deadline - now).min(STATUS_POLL_INTERVAL);
        match tokio::time::timeout(wait_for, events.recv()).await {
            Ok(Ok(_)) | Ok(Err(tokio::sync::broadcast::error::RecvError::Lagged(_))) => {}
            Ok(Err(tokio::sync::broadcast::error::RecvError::Closed)) | Err(_) => {}
        }
    }
}

pub async fn delete_session(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
) -> Result<Json<DeleteSessionResponse>, ServerError> {
    let session_id = parse_session_id(&id)?;
    let initial_tree = session_tree(&state, session_id)?;
    let mut initial_ids = initial_tree
        .iter()
        .map(|session| session.id)
        .collect::<Vec<_>>();
    initial_ids.sort_by_key(|session_id| session_id.to_string());
    let mut _guards = Vec::with_capacity(initial_ids.len());
    for descendant_id in &initial_ids {
        let guard = state
            .db
            .turn_lock(*descendant_id)
            .try_lock_owned()
            .map_err(|_| ServerError::RunningSession(id.clone()))?;
        _guards.push(guard);
    }
    let tree = session_tree(&state, session_id)?;
    let mut current_ids = tree.iter().map(|session| session.id).collect::<Vec<_>>();
    current_ids.sort_by_key(|session_id| session_id.to_string());
    if current_ids != initial_ids
        || tree
            .iter()
            .any(|session| session.status == SessionStatus::Running)
        || state.db.has_pending_reaction_for_tree(&current_ids)?
    {
        return Err(ServerError::RunningSession(id));
    }
    let session_ids = tree.iter().map(|session| session.id).collect::<Vec<_>>();
    for descendant in &tree {
        state
            .todo_tools
            .write()
            .map_err(|_| ServerError::BadRequest("session tool state lock is unavailable".into()))?
            .remove(&descendant.id);
    }
    // Remove files first: a filesystem error leaves all database rows intact
    // so the same deletion can be retried safely.
    state.transcript_mgr.delete_sessions(&session_ids)?;
    state.db.delete_session(&session_id)?;
    for descendant in &tree {
        if let Ok(handle) = state
            .child_controls
            .get_authorized(session_id, descendant.id)
        {
            let _ = state.child_controls.remove_if_current(&handle).await;
        }
    }
    for descendant in tree.iter().rev() {
        let _ = state.event_bus.publish(SystemEvent::SessionDeleted {
            session_id: descendant.id,
        });
    }
    Ok(Json(DeleteSessionResponse {
        deleted: true,
        session_id,
        deleted_sessions: tree.len(),
    }))
}

#[cfg(test)]
#[path = "routes_session_api_tests.rs"]
mod tests;
