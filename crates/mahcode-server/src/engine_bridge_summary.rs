//! Picking and calling a native model for small background drafts (commit and
//! pull request texts).

use std::time::Duration;

use mahcode_agent::summary_request::TRUNCATED_SUMMARY;
use mahcode_agent::utility::{UtilityCall, UtilityEvent};
use mahcode_agent::utility_queue::Urgency;
use mahcode_provider::CompletionRequest;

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

/// Steps 1–3 of the summarizing model resolution order:
/// 1. the session's `migration_summary_model`, if set, available, and native;
/// 2. the `MIGRATION_SUMMARY_MODEL_PREF_KEY` preference, same checks;
/// 3. the `HANDOFF_MODEL_PREF_KEY` preference, same checks.
pub(crate) fn resolve_remembered_summary_model(
    state: &AppState,
    session: Option<&SessionRecord>,
) -> Option<String> {
    if let Some(model) = session.and_then(|s| s.migration_summary_model.as_deref())
        && let Some(resolved) = validate_native_summary_model(state, model)
    {
        return Some(resolved);
    }

    for key in [MIGRATION_SUMMARY_MODEL_PREF_KEY, HANDOFF_MODEL_PREF_KEY] {
        if let Some(pref) = state.db.get_preference(key).ok().flatten()
            && let Some(resolved) = validate_native_summary_model(state, &pref)
        {
            return Some(resolved);
        }
    }

    None
}

/// Resolve a native model for bridge summarization or `Summarize` migration:
/// steps 1–3 from [`resolve_remembered_summary_model`], then step 4 (the
/// configured default model, if native), otherwise `None`.
pub(crate) fn resolve_bridge_model(
    state: &AppState,
    session: Option<&SessionRecord>,
) -> Option<String> {
    if let Some(remembered) = resolve_remembered_summary_model(state, session) {
        return Some(remembered);
    }

    let default_id = resolve_configured_model(state, None).ok()?;
    if is_cli_model(&default_id) {
        return None;
    }
    Some(default_id)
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
