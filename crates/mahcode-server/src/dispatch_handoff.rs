//! Session handoff synthesis and new-session seeding for `/handoff`.
//!
//! Reads the source session's persisted SQLite transcript directly and calls a
//! native LLM provider (never invoking external CLI engines such as Claude Code
//! or Antigravity) to generate a comprehensive handoff summary, then creates a
//! new session in the same project seeded with that summary.

use std::convert::Infallible;
use std::time::Duration;

use axum::body::{Body, Bytes};
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use mahcode_agent::{
    context::ContextAssembler,
    handoff_config::HandoffSettings,
    summary_guard::{
        Baseline, CHECKPOINT_BUDGET_CHARS, baseline_from_messages, guarded_summary,
        with_carry_over, with_checkpoint_rules,
    },
    system_prompts::DEFAULT_HANDOFF_PROMPT,
};
use mahcode_agent::summary_request::{
    TRUNCATED_SUMMARY, publish_summary_progress,
};
use mahcode_agent::CancellationToken;
use mahcode_agent::utility::UtilityEvent;
use mahcode_agent::utility_queue::Urgency;
use mahcode_core::{Message, SessionId, SessionStatus, SystemEvent};
use serde::{Deserialize, Serialize};
use tokio::sync::mpsc;

use crate::db_utility::Section;
use crate::dispatch::{load_session_history, resolve_configured_model};
use crate::session_launch::{NewSession, create_session_in_project};
use crate::utility_model::{
    CancelScope, base_model_id, failure, is_cli_model, publish_retry, require_api_model,
    utility_call,
};
use crate::{AppState, ProjectRecord, ServerError, SessionRecord};

pub const HANDOFF_MODEL_PREF_KEY: &str = "handoff_model";
pub const MIGRATION_SUMMARY_MODEL_PREF_KEY: &str = "migration_summary_model";
const HANDOFF_STREAM_IDLE_TIMEOUT: Duration = Duration::from_secs(90);

#[derive(Debug, Deserialize, Default)]
pub struct HandoffRequest {
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub override_current: bool,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct HandoffResponse {
    pub session: SessionRecord,
    pub summary: String,
    pub model: String,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct HandoffPreferenceResponse {
    pub model: Option<String>,
    /// Nothing names a model, so background jobs wait.
    #[serde(default)]
    pub off: bool,
    /// Set when asked about a chat: which utility model its handoff uses.
    /// `model` is then that section's model.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub section: Option<Section>,
}

/// NDJSON progress events emitted by `POST /api/sessions/{id}/handoff/stream`.
#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum HandoffStreamEvent {
    Status {
        stage: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        model: Option<String>,
    },
    Thinking {
        delta: String,
    },
    Delta {
        delta: String,
    },
    /// The model request failed and is repeated.
    Retry {
        attempt: usize,
        max_retries: usize,
        retry_in_seconds: u64,
        error: String,
        /// Drop the text and reasoning received so far.
        discard: bool,
    },
    /// The request is waiting for a free slot, or stopped waiting.
    Queued {
        waiting: bool,
    },
    Done(Box<HandoffResponse>),
    Error {
        message: String,
    },
}

struct PreparedHandoff {
    source_session_id: SessionId,
    source_record: SessionRecord,
    project: ProjectRecord,
    selected_model_id: String,
    prompt: String,
    history: Vec<Message>,
    override_current: bool,
    allow_running: bool,
}

fn prepare_handoff(
    state: &AppState,
    source_session_id: SessionId,
    requested_model: Option<String>,
    override_current: bool,
    allow_running: bool,
) -> Result<PreparedHandoff, ServerError> {
    let source_record = state
        .db
        .get_session(&source_session_id)?
        .ok_or_else(|| ServerError::NotFoundSession(source_session_id.to_string()))?;

    if override_current && !allow_running && source_record.status == SessionStatus::Running {
        return Err(ServerError::BadRequest(
            "Cannot override current session while a turn is running; stop it first.".into(),
        ));
    }

    let project = state
        .db
        .get_project_by_id(&source_record.project_id)?
        .ok_or_else(|| ServerError::NotFoundProject(source_record.project_id.clone()))?;

    let workspace_root = crate::routes_git::resolve_session_workspace(&project, &source_record);
    let settings = HandoffSettings::load(&workspace_root)
        .map_err(|err| ServerError::BadRequest(err.to_string()))?;

    let sessions = [source_session_id];
    let general = crate::utility_choice::setting(state);
    // For a Private chat, a request naming the General model is the picker's
    // default rather than a choice, and `.mc/handoff.md` is a project default.
    let private = state.db.sessions_section(&sessions) == Section::Private;
    let candidate_model = crate::utility_choice::pick(
        state,
        &sessions,
        crate::utility_choice::Named {
            for_this: requested_model
                .as_deref()
                .map(str::trim)
                .filter(|m| !m.is_empty() && !(private && general.as_deref() == Some(*m))),
            // The project's `.mc/handoff.md`, then the General utility model.
            settings: vec![settings.model.clone(), general.clone()],
            ..Default::default()
        },
    )
    .ok_or_else(|| crate::utility_choice::needed(state, &sessions))?;
    let candidate_model = Some(candidate_model.as_str());

    if candidate_model.is_some_and(is_cli_model) {
        return Err(ServerError::BadRequest(
            "Handoff requires a native LLM model; external CLI engines (claude-code, antigravity) are not used for handoff summarization.".into(),
        ));
    }

    let selected_model_id = resolve_configured_model(state, candidate_model)
        .map_err(|err| ServerError::BadRequest(err.to_string()))?;

    if is_cli_model(&selected_model_id) {
        return Err(ServerError::BadRequest(
            "Handoff requires a native LLM model; external CLI engines (claude-code, antigravity) are not used for handoff summarization.".into(),
        ));
    }

    let mut history = crate::bot_compactor::apply_bot_checkpoint_to_native_history(
        state,
        source_session_id,
        load_session_history(&state.db, &source_session_id)?,
    );
    ContextAssembler::bound_tool_history(&mut history);
    if history.is_empty() {
        return Err(ServerError::BadRequest(
            "Cannot handoff an empty session.".into(),
        ));
    }

    Ok(PreparedHandoff {
        source_session_id,
        source_record,
        project,
        selected_model_id,
        prompt: settings
            .prompt
            .unwrap_or_else(|| DEFAULT_HANDOFF_PROMPT.to_string()),
        history,
        override_current,
        allow_running,
    })
}

fn finalize_handoff(
    state: &AppState,
    prepared: &PreparedHandoff,
    summary: String,
) -> Result<HandoffResponse, ServerError> {
    let session = if prepared.override_current {
        let current = state
            .db
            .get_session(&prepared.source_session_id)?
            .ok_or_else(|| ServerError::NotFoundSession(prepared.source_session_id.to_string()))?;
        if !prepared.allow_running && current.status == SessionStatus::Running {
            return Err(ServerError::BadRequest(
                "Cannot override current session while a turn is running; stop it first.".into(),
            ));
        }

        let user_seed = Message::user(
            prepared.source_session_id,
            crate::automated_messages::handoff_seed(prepared.source_session_id),
        );
        let assistant_seed = Message::assistant(prepared.source_session_id, summary.clone());
        state.db.replace_session_for_handoff(
            &prepared.source_session_id,
            &mahcode_core::inference_session_id(),
            &user_seed,
            &assistant_seed,
        )?;
        let updated = state
            .db
            .get_session(&prepared.source_session_id)?
            .ok_or_else(|| ServerError::NotFoundSession(prepared.source_session_id.to_string()))?;
        let _ = state.event_bus.publish(SystemEvent::SessionHistoryChanged {
            session_id: prepared.source_session_id,
        });
        updated
    } else {
        let title = format_handoff_title(prepared.source_record.title.as_deref());
        let new_session = create_session_in_project(
            state,
            NewSession {
                project: &prepared.project,
                agent: &prepared.source_record.agent,
                title: Some(title),
                model: prepared.source_record.selected_model.clone(),
                ttl_seconds: None,
                automation_id: None,
                owner_session_id: None,
                hidden: false,
            },
        )?;

        let user_seed = Message::user(
            new_session.id,
            crate::automated_messages::handoff_seed(prepared.source_session_id),
        );
        let assistant_seed = Message::assistant(new_session.id, summary.clone());
        state.db.insert_message(&user_seed)?;
        state.db.insert_message(&assistant_seed)?;
        state
            .db
            .carry_section(&prepared.source_session_id, &new_session.id)?;
        new_session
    };

    // The General setting remembers the last model used; a Private chat's
    // choice stays out of it.
    if state.db.session_section(&prepared.source_session_id)? == Section::General {
        let _ = state
            .db
            .set_preference(HANDOFF_MODEL_PREF_KEY, &prepared.selected_model_id);
    }

    Ok(HandoffResponse {
        session,
        summary,
        model: prepared.selected_model_id.clone(),
    })
}

/// Generate a handoff summary from `source_session_id` without triggering any
/// external CLI engine, create a new session in the same project (or replace
/// the current session in place when `override_current` is `true`), seed it
/// with the summary, and cache the selected model preference.
///
/// `allow_running`: the caller already owns this session's turn (engine
/// migration), so the usual "a turn is in flight" guard does not apply.
pub async fn handoff_session(
    state: &AppState,
    source_session_id: SessionId,
    requested_model: Option<String>,
    override_current: bool,
    allow_running: bool,
) -> Result<HandoffResponse, ServerError> {
    let prepared = prepare_handoff(
        state,
        source_session_id,
        requested_model,
        override_current,
        allow_running,
    )?;
    // Engine migrations already announce themselves through the migration
    // events, so they do not get a second, handoff-shaped announcement.
    let guard = (!allow_running).then(|| {
        crate::handoff_state::HandoffGuard::start(
            state.clone(),
            prepared.source_session_id,
            crate::handoff_state::ActiveHandoff {
                model: prepared.selected_model_id.clone(),
                override_current,
            },
        )
    });
    let summary = summarize_for_handoff(state, &prepared, None).await;
    let summary = match summary {
        Ok(summary) => summary,
        Err(err) => {
            if let Some(guard) = guard {
                guard.fail(err.to_string());
            }
            return Err(err);
        }
    };
    let response = finalize_handoff(state, &prepared, summary);
    match response {
        Ok(response) => {
            if let Some(guard) = guard {
                let new_session_id = (!prepared.override_current).then_some(response.session.id);
                guard.finish(new_session_id);
            }
            Ok(response)
        }
        Err(err) => {
            if let Some(guard) = guard {
                guard.fail(err.to_string());
            }
            Err(err)
        }
    }
}

/// Stream NDJSON progress events (`status`, `thinking`, `delta`, `done`, `error`)
/// while synthesizing the handoff summary and creating or replacing the session.
pub async fn handoff_session_stream(
    state: AppState,
    source_session_id: SessionId,
    requested_model: Option<String>,
    override_current: bool,
) -> Result<Response, ServerError> {
    let prepared = prepare_handoff(
        &state,
        source_session_id,
        requested_model,
        override_current,
        false,
    )?;
    let (tx, rx) = mpsc::unbounded_channel::<HandoffStreamEvent>();

    tokio::spawn(async move {
        let guard = crate::handoff_state::HandoffGuard::start(
            state.clone(),
            prepared.source_session_id,
            crate::handoff_state::ActiveHandoff {
                model: prepared.selected_model_id.clone(),
                override_current,
            },
        );
        let _ = tx.send(HandoffStreamEvent::Status {
            stage: "streaming".to_string(),
            model: Some(prepared.selected_model_id.clone()),
        });

        let summary = match summarize_for_handoff(&state, &prepared, Some(&tx)).await {
            Ok(summary) => summary,
            Err(err) => {
                guard.fail(err.to_string());
                let _ = tx.send(HandoffStreamEvent::Error {
                    message: err.to_string(),
                });
                return;
            }
        };

        let _ = tx.send(HandoffStreamEvent::Status {
            stage: if prepared.override_current {
                "replacing_session".to_string()
            } else {
                "creating_session".to_string()
            },
            model: None,
        });

        match finalize_handoff(&state, &prepared, summary) {
            Ok(response) => {
                let new_session_id = (!prepared.override_current).then_some(response.session.id);
                guard.finish(new_session_id);
                let _ = tx.send(HandoffStreamEvent::Done(Box::new(response)));
            }
            Err(err) => {
                guard.fail(err.to_string());
                let _ = tx.send(HandoffStreamEvent::Error {
                    message: err.to_string(),
                });
            }
        }
    });

    let stream = futures_util::stream::unfold(rx, |mut rx| async move {
        loop {
            let event = rx.recv().await?;
            if let Ok(mut line) = serde_json::to_string(&event) {
                line.push('\n');
                return Some((Ok::<Bytes, Infallible>(Bytes::from(line)), rx));
            }
        }
    });

    Ok((
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, "application/x-ndjson; charset=utf-8"),
            (header::CACHE_CONTROL, "no-cache"),
        ],
        Body::from_stream(stream),
    )
        .into_response())
}

fn format_handoff_title(source_title: Option<&str>) -> String {
    let trimmed = source_title.map(str::trim).unwrap_or("");
    if trimmed.is_empty() {
        return "Handoff Session".to_string();
    }
    if trimmed.starts_with("Handoff:") {
        return trimmed.to_string();
    }
    format!("Handoff: {trimmed}")
}

/// Synthesize the handoff document, retrying once and carrying over the
/// earlier checkpoint or briefing when the result loses it.
async fn summarize_for_handoff(
    state: &AppState,
    prepared: &PreparedHandoff,
    stream_tx: Option<&mpsc::UnboundedSender<HandoffStreamEvent>>,
) -> Result<String, ServerError> {
    let baseline = baseline_from_messages(&prepared.history);
    let baselines: Vec<Baseline> = baseline.as_deref().map(Baseline::whole).into_iter().collect();
    let stop = CancelScope::register(prepared.source_session_id);
    let guarded = guarded_summary(&baselines, CHECKPOINT_BUDGET_CHARS, |feedback| {
        synthesize_handoff_summary(state, prepared, feedback, stream_tx, stop.token())
    })
    .await?;
    // A stop during the quality retry must not commit the first attempt.
    if stop.token().is_cancelled() {
        return Err(ServerError::UtilityModel("handoff was stopped".into()));
    }
    Ok(match (&baseline, &guarded.loss) {
        (Some(baseline), Some(_)) => {
            with_carry_over(&guarded.text, baseline, CHECKPOINT_BUDGET_CHARS)
        }
        _ => guarded.text,
    })
}

async fn synthesize_handoff_summary(
    state: &AppState,
    prepared: &PreparedHandoff,
    feedback: Option<String>,
    stream_tx: Option<&mpsc::UnboundedSender<HandoffStreamEvent>>,
    cancel: CancellationToken,
) -> Result<String, ServerError> {
    let source_session_id = prepared.source_session_id;
    let selected_model_id = prepared.selected_model_id.as_str();
    let mut history = prepared.history.clone();
    crate::automated_messages::senders(&state.db, source_session_id).mark_messages(&mut history);
    // A retry must not append a second document to the live preview.
    let preview = feedback.is_none();

    let mut request_messages = Vec::with_capacity(history.len() + 2);
    request_messages.push(Message::system(
        source_session_id,
        format!(
            "{}\n\nDo not call tools; return only the handoff document.",
            with_checkpoint_rules(&prepared.prompt)
        ),
    ));
    request_messages.extend(history);
    request_messages.push(Message::user(
        source_session_id,
        "Generate the comprehensive session handoff document now.",
    ));
    if let Some(feedback) = feedback {
        request_messages.push(Message::user(source_session_id, feedback));
    }

    let reply = utility_call(state, selected_model_id, request_messages)?
        .output_limit(base_model_id(state, selected_model_id))
        .urgency(Urgency::waiting())
        .idle_timeout(HANDOFF_STREAM_IDLE_TIMEOUT)
        .cancel(cancel)
        .run(|event| {
            publish_retry(state, source_session_id, &event, preview);
            // Retries reach the requesting client even when its preview is off.
            let line = match event {
                UtilityEvent::Retrying(notice) => Some(HandoffStreamEvent::Retry {
                    attempt: notice.attempt,
                    max_retries: notice.max_retries,
                    retry_in_seconds: notice.retry_in_seconds,
                    error: notice.error.clone(),
                    discard: preview && notice.discard,
                }),
                UtilityEvent::Queued => Some(HandoffStreamEvent::Queued { waiting: true }),
                UtilityEvent::Dequeued => Some(HandoffStreamEvent::Queued { waiting: false }),
                UtilityEvent::Content(delta) if preview => {
                    publish_summary_progress(&state.event_bus, source_session_id, delta, false);
                    Some(HandoffStreamEvent::Delta {
                        delta: delta.to_string(),
                    })
                }
                UtilityEvent::Thinking(delta) if preview => {
                    publish_summary_progress(&state.event_bus, source_session_id, delta, true);
                    Some(HandoffStreamEvent::Thinking {
                        delta: delta.to_string(),
                    })
                }
                _ => None,
            };
            if let (Some(tx), Some(line)) = (stream_tx, line) {
                let _ = tx.send(line);
            }
        })
        .await
        .map_err(|error| failure("handoff", error))?;
    if reply.truncated {
        return Err(ServerError::BadRequest(TRUNCATED_SUMMARY.into()));
    }
    Ok(reply.text().trim().to_string())
}

#[cfg(test)]
#[path = "dispatch_handoff_tests.rs"]
mod tests;

#[derive(Debug, Default, Deserialize)]
pub struct HandoffModelQuery {
    pub session: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct SetHandoffModelRequest {
    pub model: Option<String>,
}

fn preference(state: &AppState, model: Option<String>) -> HandoffPreferenceResponse {
    let off = model.is_none() && crate::utility_choice::chosen_default(state).is_none();
    HandoffPreferenceResponse {
        model,
        off,
        section: None,
    }
}

/// `GET /api/handoff/model` — return the cached handoff/utility model preference.
pub async fn get_handoff_model_handler(
    axum::extract::State(state): axum::extract::State<AppState>,
    axum::extract::Query(query): axum::extract::Query<HandoffModelQuery>,
) -> Result<axum::Json<HandoffPreferenceResponse>, ServerError> {
    if let Some(id) = query.session.as_deref() {
        let id = crate::routes::parse_session_id(id)?;
        if state.db.session_section(&id)? == Section::Private {
            let model = crate::utility_choice::private_setting(&state);
            return Ok(axum::Json(HandoffPreferenceResponse {
                off: model.is_none(),
                model,
                section: Some(Section::Private),
            }));
        }
    }
    let model = state.db.get_preference(HANDOFF_MODEL_PREF_KEY)?;
    Ok(axum::Json(preference(&state, model)))
}

/// `PUT /api/handoff/model` — persist or clear the global default utility model
/// used for compacting, summarizing, and handoffs.
pub async fn set_handoff_model_handler(
    axum::extract::State(state): axum::extract::State<AppState>,
    axum::Json(payload): axum::Json<SetHandoffModelRequest>,
) -> Result<axum::Json<HandoffPreferenceResponse>, ServerError> {
    let trimmed = payload
        .model
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());

    let Some(raw_model) = trimmed else {
        state.db.delete_preference(HANDOFF_MODEL_PREF_KEY)?;
        return Ok(axum::Json(preference(&state, None)));
    };

    require_api_model(raw_model, "The utility model")?;

    let resolved = resolve_configured_model(&state, Some(raw_model))
        .map_err(|err| ServerError::BadRequest(err.to_string()))?;

    require_api_model(&resolved, "The utility model")?;

    state.db.set_preference(HANDOFF_MODEL_PREF_KEY, &resolved)?;
    Ok(axum::Json(preference(&state, Some(resolved))))
}
