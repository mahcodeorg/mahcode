//! The server side of utility model calls: which models may serve them, how a
//! selected model id becomes a [`UtilityCall`], and how its retries and stops
//! reach the user.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{LazyLock, Mutex};

use mahcode_agent::summary_request::publish_summary_retry;
use mahcode_agent::utility::{RetryNotice, UtilityCall, UtilityError, UtilityEvent};
use mahcode_agent::{CancellationToken, RetryPolicy};
use mahcode_core::{Message, SessionId, SystemEvent};

use crate::AppState;
use crate::dispatch_provider::{parse_model_and_effort, resolve_provider_for_model};
use crate::error::ServerError;

/// Whether `model_id` runs through a CLI engine, which can drive a chat but
/// can never serve a utility call.
pub(crate) fn is_cli_model(model_id: &str) -> bool {
    crate::dispatch_external::detect_external_engine(Some(model_id.trim()), "", None).is_some()
}

/// Refuse a CLI engine model for `purpose`, with a message naming the model.
pub(crate) fn require_api_model(model_id: &str, purpose: &str) -> Result<(), ServerError> {
    if is_cli_model(model_id) {
        return Err(ServerError::BadRequest(format!(
            "{purpose} needs an API provider model; {} runs through a CLI engine",
            model_id.trim()
        )));
    }
    Ok(())
}

/// The retry policy of this server's sessions.
pub(crate) fn retry_policy(state: &AppState) -> RetryPolicy {
    RetryPolicy::new(state.max_provider_retries)
}

/// `(provider/model, effort)` for a selected id. A listed model whose own name
/// ends like an effort level (`...-max`) is left whole.
fn split_selected(state: &AppState, model_id: &str) -> (String, Option<String>) {
    let listed = state.models.contains_key(model_id)
        || state
            .discovered_models
            .read()
            .is_ok_and(|models| models.contains_key(model_id));
    if listed {
        (model_id.to_string(), None)
    } else {
        parse_model_and_effort(model_id)
    }
}

/// A selected model id, resolved to its provider and request settings.
pub(crate) fn utility_call(
    state: &AppState,
    selected_model_id: &str,
    messages: Vec<Message>,
) -> Result<UtilityCall, ServerError> {
    require_api_model(selected_model_id, "This action")?;
    let (base, effort) = split_selected(state, selected_model_id);
    let api_model = base.split_once('/').map_or(base.as_str(), |(_, slug)| slug);
    let provider = resolve_provider_for_model(state, &base);
    Ok(UtilityCall::new(provider, api_model, messages)
        .images(state.model_supports_images(&base))
        .effort(effort)
        .retry(retry_policy(state)))
}

/// The model id without its effort selector, for output-limit lookups.
pub(crate) fn base_model_id(state: &AppState, selected_model_id: &str) -> String {
    split_selected(state, selected_model_id).0
}

/// A failed call as a server error that outer loops must not repeat: the
/// transport retries are already used up.
pub(crate) fn failure(what: &str, error: UtilityError) -> ServerError {
    ServerError::UtilityModel(match error {
        UtilityError::Cancelled => format!("{what} was stopped"),
        UtilityError::Empty => format!("{what} returned an empty reply"),
        UtilityError::Provider(error) => format!("{what} provider error: {error}"),
    })
}

/// Show a retry on the session's progress card. `preview` is whether that card
/// shows this call's text.
pub(crate) fn publish_retry(
    state: &AppState,
    session_id: SessionId,
    event: &UtilityEvent<'_>,
    preview: bool,
) {
    if let UtilityEvent::Retrying(notice) = event {
        publish_summary_retry(&state.event_bus, session_id, notice, preview);
    }
}

/// Show a retry on the banner of the combine job locking `session_id`.
pub(crate) fn publish_combine_retry(state: &AppState, session_id: SessionId, notice: &RetryNotice) {
    let Some(job) = crate::combine_state::active_combine(&session_id) else {
        return;
    };
    let _ = state.event_bus.publish(SystemEvent::SessionCombineRetry {
        session_ids: crate::combine_state::sessions_of_job(&job.job_id),
        job_id: job.job_id,
        attempt: notice.attempt,
        max_retries: notice.max_retries,
        retry_in_seconds: notice.retry_in_seconds,
        error: notice.error.clone(),
    });
}

type Stops = Mutex<HashMap<SessionId, Vec<(u64, CancellationToken)>>>;

static STOPS: LazyLock<Stops> = LazyLock::new(Mutex::default);
static NEXT_SCOPE: AtomicU64 = AtomicU64::new(0);

/// Lets a session stop end the utility calls made for it. Separate from the
/// turn's cancellation map so it never replaces a running turn's token.
pub(crate) struct CancelScope {
    session_id: SessionId,
    id: u64,
    token: CancellationToken,
}

impl CancelScope {
    pub(crate) fn register(session_id: SessionId) -> Self {
        let id = NEXT_SCOPE.fetch_add(1, Ordering::Relaxed);
        let token = CancellationToken::new();
        STOPS
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .entry(session_id)
            .or_default()
            .push((id, token.clone()));
        Self {
            session_id,
            id,
            token,
        }
    }

    pub(crate) fn token(&self) -> CancellationToken {
        self.token.clone()
    }
}

impl Drop for CancelScope {
    fn drop(&mut self) {
        let mut stops = STOPS.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(scopes) = stops.get_mut(&self.session_id) {
            scopes.retain(|(id, _)| *id != self.id);
            if scopes.is_empty() {
                stops.remove(&self.session_id);
            }
        }
    }
}

/// Stop every utility call registered for `session_id`.
pub(crate) fn stop_session_calls(session_id: SessionId) {
    let stops = STOPS.lock().unwrap_or_else(|e| e.into_inner());
    for (_, token) in stops.get(&session_id).into_iter().flatten() {
        token.cancel();
    }
}

#[cfg(test)]
#[path = "utility_model_tests.rs"]
mod tests;
