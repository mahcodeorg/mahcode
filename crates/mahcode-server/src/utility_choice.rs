//! The one place that decides which model a background job may use.
//!
//! A chat's work belongs to the General or the Private utility model (see
//! `db_utility`). General: the model named for exactly this (a bot's own
//! model, one picked for the action), the caller's model, the job's settings,
//! a default model the user chose, and the free model the chat itself already
//! runs on. Private: the model named for exactly this, or the Private utility
//! model, and nothing else. With none the job waits; neither section ever
//! stands in for the other.

use mahcode_core::SessionId;

use crate::db_bots::BotRecord;
use crate::db_utility::Section;
use crate::dispatch_handoff::HANDOFF_MODEL_PREF_KEY;
use crate::utility_model::is_cli_model;
use crate::{AppState, ServerError};

/// Preference holding the Private utility model.
pub(crate) const PRIVATE_MODEL_PREF_KEY: &str = "utility_model_private";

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
/// One Private chat among them makes the whole job Private.
pub(crate) fn pick(state: &AppState, sessions: &[SessionId], named: Named<'_>) -> Option<String> {
    if state.db.sessions_section(sessions) == Section::Private {
        return text(named.for_this).or_else(|| private_setting(state));
    }
    text(named.for_this)
        .or_else(|| text(named.passed))
        .or_else(|| named.settings.iter().find_map(|m| text(m.as_deref())))
        .or_else(|| chosen_default(state))
        .or_else(|| own_free_model(state, sessions))
}

/// The General utility model from Settings.
pub(crate) fn setting(state: &AppState) -> Option<String> {
    let value = state.db.get_preference(HANDOFF_MODEL_PREF_KEY).ok().flatten();
    text(value.as_deref())
}

/// The Private utility model. One known to record text is never used.
pub(crate) fn private_setting(state: &AppState) -> Option<String> {
    let value = state.db.get_preference(PRIVATE_MODEL_PREF_KEY).ok().flatten();
    text(value.as_deref()).filter(|m| !records_text(m) && !is_cli_model(m))
}

/// A free model of the Kilo gateway, by the ways its catalog names one: `:free`,
/// the routers `kilo-auto/free` and `openrouter/free`, `-free`, and the
/// `-contributor` models. Kilo marks all of these as training on prompts.
pub(crate) fn is_kilo_free(model: &str) -> bool {
    let base = crate::routes::strip_model_effort_suffix(model);
    base.starts_with("kilo/")
        && [":free", "/free", "-free", "-contributor"]
            .iter()
            .any(|marker| base.ends_with(marker))
}

/// Free tiers whose terms say that submitted text is logged or may be used to
/// improve models.
pub(crate) fn records_text(model: &str) -> bool {
    let base = crate::routes::strip_model_effort_suffix(model);
    is_kilo_free(base)
        || base.starts_with("opencode-free/")
        || (base.starts_with("opencode/") && base.ends_with("-free"))
}

/// The error for a job that found no model for the chats in `sessions`.
pub(crate) fn needed(state: &AppState, sessions: &[SessionId]) -> ServerError {
    ServerError::UtilityModelNeeded(state.db.sessions_section(sessions))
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
            (is_kilo_free(base) && state.model_is_available(base))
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
        Err(ServerError::UtilityModelNeeded(_))
    )
}

#[cfg(test)]
#[path = "utility_choice_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "utility_sections_tests.rs"]
mod section_tests;
