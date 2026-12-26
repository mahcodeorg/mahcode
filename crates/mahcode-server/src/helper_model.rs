//! The one place that decides which model a background job may use.
//!
//! The built-in free model sends text to a third party, so jobs use it only
//! when someone chose it. In order: the model named for exactly this (a bot's
//! compaction model, one picked for the action), the caller's model, the
//! job's settings, a default model the user chose, and the free model the chat
//! itself already runs on. With none of these the job waits.

use mahcode_core::SessionId;

use crate::db_bots::BotRecord;
use crate::dispatch_handoff::HANDOFF_MODEL_PREF_KEY;
use crate::utility_model::is_cli_model;
use crate::{AppState, ServerError};

/// The models a job could name, strongest first.
#[derive(Default)]
pub(crate) struct Named<'a> {
    /// Chosen for exactly this job. Always wins.
    pub for_this: Option<&'a str>,
    /// The caller's model, which may only be a default passed along.
    pub passed: Option<&'a str>,
    /// Settings this job follows, in order.
    pub settings: Vec<Option<String>>,
}

fn text(model: Option<&str>) -> Option<String> {
    model
        .map(str::trim)
        .filter(|id| !id.is_empty())
        .map(str::to_string)
}

/// The model for a job that reads the chats in `sessions`; `None`: it waits.
pub(crate) fn pick(state: &AppState, sessions: &[SessionId], named: Named<'_>) -> Option<String> {
    text(named.for_this)
        .or_else(|| text(named.passed))
        .or_else(|| named.settings.iter().find_map(|m| text(m.as_deref())))
        .or_else(|| chosen_default(state))
        .or_else(|| own_free_model(state, sessions))
}

/// The "Helper model" from Settings.
pub(crate) fn setting(state: &AppState) -> Option<String> {
    let value = state.db.get_preference(HANDOFF_MODEL_PREF_KEY).ok().flatten();
    text(value.as_deref())
}

/// The configured default model, when the user wrote or passed it.
pub(crate) fn chosen_default(state: &AppState) -> Option<String> {
    if state.db.default_model_is_builtin() {
        return None;
    }
    state.default_model.clone().filter(|id| !is_cli_model(id))
}

/// The free Kilo model every one of `sessions` already runs on (the first's).
fn own_free_model(state: &AppState, sessions: &[SessionId]) -> Option<String> {
    let models: Option<Vec<String>> = sessions
        .iter()
        .map(|id| {
            let model = state.db.get_session(id).ok().flatten()?.selected_model?;
            let base = crate::routes::strip_model_effort_suffix(&model);
            (base.starts_with("kilo/") && base.ends_with(":free") && state.model_is_available(base))
                .then(|| base.to_string())
        })
        .collect();
    models?.into_iter().next()
}

/// Whether `bot`'s notes and shortening wait for a model to be chosen.
pub(crate) fn missing_for(state: &AppState, bot: &BotRecord) -> bool {
    matches!(
        crate::bot_compactor::resolve_compactor_model(
            state,
            bot.compactor_model.as_deref(),
            None,
            Some(bot.session_id),
        ),
        Err(ServerError::HelperNeeded)
    )
}

#[cfg(test)]
#[path = "helper_model_tests.rs"]
mod tests;
