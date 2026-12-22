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
use futures_util::StreamExt;
use mahcode_agent::{
    context::ContextAssembler,
    handoff_config::HandoffSettings,
    summary_guard::{
        Baseline, CHECKPOINT_BUDGET_CHARS, HANDOFF_SEED_PREFIX, baseline_from_messages, guarded_summary,
        with_carry_over, with_checkpoint_rules,
    },
    system_prompts::DEFAULT_HANDOFF_PROMPT,
};
use mahcode_agent::summary_request::{
    TRUNCATED_SUMMARY, open_summary_stream, set_summary_output_limit_for,
};
use mahcode_core::{Message, SessionId, SessionStatus, SystemEvent};
use mahcode_provider::{CompletionRequest, StreamChunk, ThinkingConfig};
use serde::{Deserialize, Serialize};
use tokio::sync::mpsc;

use crate::dispatch::{load_session_history, resolve_configured_model, resolve_provider_for_model};
use crate::session_launch::{NewSession, create_session_in_project};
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

    let candidate_model = requested_model
        .as_deref()
        .map(str::trim)
        .filter(|m| !m.is_empty())
        .or(settings.model.as_deref());

    if is_external_cli_model(candidate_model) {
        return Err(ServerError::BadRequest(
            "Handoff requires a native LLM model; external CLI engines (claude-code, antigravity) are not used for handoff summarization.".into(),
        ));
    }

    let selected_model_id = resolve_configured_model(state, candidate_model)
        .map_err(|err| ServerError::BadRequest(err.to_string()))?;

    if is_external_cli_model(Some(&selected_model_id)) {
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
            format!("{HANDOFF_SEED_PREFIX}{}`:", prepared.source_session_id),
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
            format!("{HANDOFF_SEED_PREFIX}{}`:", prepared.source_session_id),
        );
        let assistant_seed = Message::assistant(new_session.id, summary.clone());
        state.db.insert_message(&user_seed)?;
        state.db.insert_message(&assistant_seed)?;
        new_session
    };

    let _ = state
        .db
        .set_preference(HANDOFF_MODEL_PREF_KEY, &prepared.selected_model_id);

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

fn is_external_cli_model(model: Option<&str>) -> bool {
    crate::dispatch_external::detect_external_engine(model, "coder", None).is_some()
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

/// Split a selected handoff model id into `(base_model_id, api_model, effort)`.
///
/// The effort suffix (`#high`, `:low`, ...) is a mahcode-side selector, never
/// part of the upstream model name, so it is stripped before routing and sent
/// as a reasoning-effort setting instead. The `provider/` prefix is kept for
/// provider resolution and dropped from the upstream model name.
fn handoff_request_model(selected_model_id: &str) -> (String, String, Option<String>) {
    let (base_model_id, effort) =
        crate::dispatch_provider::parse_model_and_effort(selected_model_id);
    let api_model = base_model_id
        .split_once('/')
        .map_or(base_model_id.as_str(), |(_, slug)| slug)
        .to_string();
    (base_model_id, api_model, effort)
}

/// Publish one chunk of the summary as a live progress event.
///
/// The event is transient (never persisted): it only drives the on-screen
/// preview of the summary while it is being written.
fn publish_summary_progress(
    state: &AppState,
    session_id: SessionId,
    delta: &str,
    thinking: bool,
) {
    let _ = state.event_bus.publish(SystemEvent::SessionSummaryProgress {
        session_id,
        delta: delta.to_string(),
        thinking,
    });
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
    let guarded = guarded_summary(&baselines, CHECKPOINT_BUDGET_CHARS, |feedback| {
        synthesize_handoff_summary(state, prepared, feedback, stream_tx)
    })
    .await?;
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
) -> Result<String, ServerError> {
    let source_session_id = prepared.source_session_id;
    let selected_model_id = prepared.selected_model_id.as_str();
    let history = prepared.history.clone();
    // A retry must not append a second document to the live preview.
    let preview = feedback.is_none();
    let stream_tx = stream_tx.filter(|_| preview);
    let (base_model_id, api_model, effort) = handoff_request_model(selected_model_id);
    let provider = resolve_provider_for_model(state, &base_model_id);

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

    let mut request = CompletionRequest::new(api_model, request_messages);
    request.supports_images = state.model_supports_images(&base_model_id);
    request.thinking = effort.map(ThinkingConfig::for_effort);
    set_summary_output_limit_for(&mut request, &base_model_id);
    let mut stream = tokio::time::timeout(
        HANDOFF_STREAM_IDLE_TIMEOUT,
        open_summary_stream(provider.as_ref(), &mut request),
    )
        .await
        .map_err(|_| {
            ServerError::BadRequest(format!(
                "handoff provider did not open a response stream within {} seconds",
                HANDOFF_STREAM_IDLE_TIMEOUT.as_secs()
            ))
        })?
        .map_err(|err| ServerError::BadRequest(format!("handoff provider error: {err}")))?;

    let mut summary_buf = String::new();
    while let Some(chunk) = tokio::time::timeout(HANDOFF_STREAM_IDLE_TIMEOUT, stream.next())
        .await
        .map_err(|_| {
            ServerError::BadRequest(format!(
                "handoff provider stream stalled for {} seconds",
                HANDOFF_STREAM_IDLE_TIMEOUT.as_secs()
            ))
        })?
    {
        match chunk {
            Ok(chunk) if chunk.is_truncation() => {
                return Err(ServerError::BadRequest(TRUNCATED_SUMMARY.into()));
            }
            Ok(StreamChunk::Thinking(delta)) => {
                if !delta.is_empty() {
                    if let Some(tx) = stream_tx {
                        let _ = tx.send(HandoffStreamEvent::Thinking { delta: delta.clone() });
                    }
                    if preview {
                        publish_summary_progress(state, source_session_id, &delta, true);
                    }
                }
            }
            Ok(StreamChunk::Content(delta)) => {
                if !delta.is_empty() {
                    summary_buf.push_str(&delta);
                    if let Some(tx) = stream_tx {
                        let _ = tx.send(HandoffStreamEvent::Delta { delta: delta.clone() });
                    }
                    if preview {
                        publish_summary_progress(state, source_session_id, &delta, false);
                    }
                }
            }
            Ok(StreamChunk::Done(_)) => break,
            Ok(_) => {}
            Err(err) => {
                return Err(ServerError::BadRequest(format!(
                    "handoff provider stream failed: {err}"
                )));
            }
        }
    }

    let trimmed = summary_buf.trim().to_string();
    if trimmed.is_empty() {
        return Err(ServerError::BadRequest(
            "handoff provider returned an empty summary".into(),
        ));
    }
    Ok(trimmed)
}

#[cfg(test)]
#[path = "dispatch_handoff_tests.rs"]
mod tests;

#[derive(Debug, Deserialize)]
pub struct SetHandoffModelRequest {
    pub model: Option<String>,
}

/// `GET /api/handoff/model` — return the cached handoff/utility model preference.
pub async fn get_handoff_model_handler(
    axum::extract::State(state): axum::extract::State<AppState>,
) -> Result<axum::Json<HandoffPreferenceResponse>, ServerError> {
    let model = state.db.get_preference(HANDOFF_MODEL_PREF_KEY)?;
    Ok(axum::Json(HandoffPreferenceResponse { model }))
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
        return Ok(axum::Json(HandoffPreferenceResponse { model: None }));
    };

    if crate::dispatch_external::detect_external_engine(Some(raw_model), "coder", None).is_some() {
        return Err(ServerError::BadRequest(
            "Utility model must be a native LLM model; external CLI engines are not supported for compacting, summarizing, or handoffs."
                .into(),
        ));
    }

    let resolved = resolve_configured_model(&state, Some(raw_model))
        .map_err(|err| ServerError::BadRequest(err.to_string()))?;

    if crate::dispatch_external::detect_external_engine(Some(&resolved), "coder", None).is_some() {
        return Err(ServerError::BadRequest(
            "Utility model must be a native LLM model; external CLI engines are not supported for compacting, summarizing, or handoffs."
                .into(),
        ));
    }

    state.db.set_preference(HANDOFF_MODEL_PREF_KEY, &resolved)?;
    Ok(axum::Json(HandoffPreferenceResponse {
        model: Some(resolved),
    }))
}
