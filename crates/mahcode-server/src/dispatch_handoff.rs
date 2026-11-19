//! Session handoff synthesis and new-session seeding for `/handoff`.
//!
//! Reads the source session's persisted SQLite transcript directly and calls a
//! native LLM provider (never invoking external CLI engines such as Claude Code
//! or Antigravity) to generate a comprehensive handoff summary, then creates a
//! new session in the same project seeded with that summary.

use std::time::Duration;

use futures_util::StreamExt;
use mahcode_agent::{
    context::ContextAssembler,
    handoff_config::HandoffSettings,
    system_prompts::DEFAULT_HANDOFF_PROMPT,
};
use mahcode_core::{Message, SessionId};
use mahcode_provider::{CompletionRequest, StreamChunk};
use serde::{Deserialize, Serialize};

use crate::dispatch::{load_session_history, resolve_configured_model, resolve_provider_for_model};
use crate::session_launch::{NewSession, create_session_in_project};
use crate::{AppState, ServerError, SessionRecord};

pub const HANDOFF_MODEL_PREF_KEY: &str = "handoff_model";
const HANDOFF_STREAM_IDLE_TIMEOUT: Duration = Duration::from_secs(90);

#[derive(Debug, Deserialize, Default)]
pub struct HandoffRequest {
    #[serde(default)]
    pub model: Option<String>,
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

/// Generate a handoff summary from `source_session_id` without triggering any
/// external CLI engine, create a new session in the same project, seed it with
/// the summary, and cache the selected model preference.
pub async fn handoff_session(
    state: &AppState,
    source_session_id: SessionId,
    requested_model: Option<String>,
) -> Result<HandoffResponse, ServerError> {
    let source_record = state
        .db
        .get_session(&source_session_id)?
        .ok_or_else(|| ServerError::NotFoundSession(source_session_id.to_string()))?;

    let project = state
        .db
        .get_project_by_id(&source_record.project_id)?
        .ok_or_else(|| ServerError::NotFoundProject(source_record.project_id.clone()))?;

    let workspace_root = std::path::PathBuf::from(&project.path);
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

    let mut history = load_session_history(&state.db, &source_session_id)?;
    ContextAssembler::bound_tool_history(&mut history);
    if history.is_empty() {
        return Err(ServerError::BadRequest(
            "Cannot handoff an empty session.".into(),
        ));
    }

    let summary = synthesize_handoff_summary(
        state,
        source_session_id,
        &selected_model_id,
        settings.prompt.as_deref().unwrap_or(DEFAULT_HANDOFF_PROMPT),
        history,
    )
    .await?;

    let title = format_handoff_title(source_record.title.as_deref());
    let new_session = create_session_in_project(
        state,
        NewSession {
            project: &project,
            agent: &source_record.agent,
            title: Some(title),
            model: source_record.selected_model.clone(),
            ttl_seconds: None,
            automation_id: None,
        },
    )?;

    let user_seed = Message::user(
        new_session.id,
        format!("Session handoff from `{source_session_id}`:"),
    );
    let assistant_seed = Message::assistant(new_session.id, summary.clone());
    state.db.insert_message(&user_seed)?;
    state.db.insert_message(&assistant_seed)?;

    let _ = state
        .db
        .set_preference(HANDOFF_MODEL_PREF_KEY, &selected_model_id);

    Ok(HandoffResponse {
        session: new_session,
        summary,
        model: selected_model_id,
    })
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

async fn synthesize_handoff_summary(
    state: &AppState,
    source_session_id: SessionId,
    selected_model_id: &str,
    prompt: &str,
    history: Vec<Message>,
) -> Result<String, ServerError> {
    let provider = resolve_provider_for_model(state, selected_model_id);
    let normalized_model = selected_model_id
        .split_once('/')
        .map(|(_, slug)| slug.to_string())
        .unwrap_or_else(|| selected_model_id.to_string());

    let mut request_messages = Vec::with_capacity(history.len() + 2);
    request_messages.push(Message::system(
        source_session_id,
        format!("{prompt}\n\nDo not call tools; return only the handoff document."),
    ));
    request_messages.extend(history);
    request_messages.push(Message::user(
        source_session_id,
        "Generate the comprehensive session handoff document now.",
    ));

    let request = CompletionRequest::new(normalized_model, request_messages);
    let mut stream = tokio::time::timeout(HANDOFF_STREAM_IDLE_TIMEOUT, provider.stream(&request))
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
            Ok(StreamChunk::Content(delta)) => summary_buf.push_str(&delta),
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
