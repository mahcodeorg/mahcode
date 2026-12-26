//! Picking and calling a native model for small background drafts (commit and
//! pull request texts).

use std::time::Duration;

use mahcode_agent::summary_request::TRUNCATED_SUMMARY;
use mahcode_agent::utility::{UtilityCall, UtilityEvent};
use mahcode_agent::utility_queue::Urgency;
use mahcode_provider::CompletionRequest;

use mahcode_core::SessionId;
use crate::ServerError;
use crate::db_utility::Section;
use crate::AppState;
use crate::db::SessionRecord;
use crate::dispatch::resolve_configured_model;
use crate::dispatch_handoff::{HANDOFF_MODEL_PREF_KEY, MIGRATION_SUMMARY_MODEL_PREF_KEY};
use crate::utility_model::{base_model_id, failure, is_cli_model, utility_call};

fn validate_native_summary_model(state: &AppState, candidate: &str) -> Option<String> {
    let trimmed = candidate.trim();
    if trimmed.is_empty() || is_cli_model(trimmed) {
        return None;
    }
    let resolved = resolve_configured_model(state, Some(trimmed)).ok()?;
    if is_cli_model(&resolved) {
        return None;
    }
    Some(resolved)
}

/// The model for a bridge summary or a git draft: the session's own
/// `migration_summary_model`, the migration and General utility settings, then
/// what [`crate::utility_choice::pick`] falls back to. A Private chat takes
/// none of these, only the Private utility model.
pub(crate) fn resolve_bridge_model(
    state: &AppState,
    session: Option<&SessionRecord>,
) -> Option<String> {
    let usable = |m: Option<String>| m.and_then(|m| validate_native_summary_model(state, &m));
    let own = session.and_then(|s| s.migration_summary_model.clone());
    let sessions: Vec<SessionId> = session.map(|s| s.id).into_iter().collect();
    let preference = |key| state.db.get_preference(key).ok().flatten();
    let picked = crate::utility_choice::pick(
        state,
        &sessions,
        crate::utility_choice::Named {
            settings: [
                own,
                preference(MIGRATION_SUMMARY_MODEL_PREF_KEY),
                preference(HANDOFF_MODEL_PREF_KEY),
            ]
            .into_iter()
            .map(usable)
            .collect(),
            ..Default::default()
        },
    )?;
    validate_native_summary_model(state, &picked)
}

/// The model for a git draft of a workspace: Private when any of its chats is.
pub(crate) fn resolve_draft_model(
    state: &AppState,
    workspace_id: &str,
) -> Result<String, ServerError> {
    let section = state.db.workspace_section(workspace_id)?;
    let picked = match section {
        Section::General => resolve_bridge_model(state, None),
        Section::Private => crate::utility_choice::private_setting(state)
            .and_then(|m| validate_native_summary_model(state, &m)),
    };
    picked.ok_or(ServerError::UtilityModelNeeded(section))
}

/// The utility call for a prepared summary request to `model_id`. A request
/// that asks for output room gets the model's summary cap.
pub(crate) fn call_for_request(
    state: &AppState,
    model_id: &str,
    request: CompletionRequest,
) -> Result<UtilityCall, String> {
    let call = utility_call(state, model_id, request.messages).map_err(|err| err.to_string())?;
    Ok(match request.max_tokens {
        Some(_) => call.output_limit(base_model_id(state, model_id)),
        None => call,
    })
}

/// Run `call`, giving each attempt `timeout`, and return its full text.
/// `on_retry` sees the call's events so progress can report retries.
pub(crate) async fn collect_summary_with_timeout(
    call: UtilityCall,
    timeout: Duration,
    on_retry: impl FnMut(&UtilityEvent<'_>) + Send,
) -> Result<String, String> {
    let mut on_retry = on_retry;
    // A turn, or a person who asked for a draft, is waiting.
    let reply = call
        .urgency(Urgency::waiting())
        .idle_timeout(timeout)
        .attempt_timeout(timeout)
        .run(|event| on_retry(&event))
        .await
        .map_err(|err| failure("summary", err).to_string())?;
    if reply.truncated {
        return Err(TRUNCATED_SUMMARY.to_string());
    }
    Ok(reply.text().trim().to_string())
}

#[cfg(test)]
#[path = "engine_bridge_summary_tests.rs"]
mod engine_bridge_summary_tests;
