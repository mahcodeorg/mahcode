//! `/api/utility-models`: the General and Private utility models and which of
//! the two new bots start with.

use axum::Json;
use axum::extract::State;
use serde::{Deserialize, Serialize};

use crate::AppState;
use crate::db_utility::Section;
use crate::dispatch_handoff::HANDOFF_MODEL_PREF_KEY;
use crate::dispatch_provider::resolve_configured_model;
use crate::error::ServerError;
use crate::personal::BotKind;
use crate::utility_choice::{PRIVATE_MODEL_PREF_KEY, records_text};
use crate::utility_model::require_api_model;

const NEW_PROJECT_BOT_PREF_KEY: &str = "new_project_bot_utility";
const NEW_PERSONAL_BOT_PREF_KEY: &str = "new_personal_bot_utility";

#[derive(Debug, Serialize)]
pub struct UtilityModels {
    pub general: Option<String>,
    pub private: Option<String>,
    /// General jobs have no model at all: they are paused.
    pub general_off: bool,
    /// Free models that answer without a key, best first.
    pub free_models: Vec<String>,
    pub new_project_bots: Section,
    pub new_personal_bots: Section,
}

/// Absent fields are left as they are; `null` or empty clears a model.
#[derive(Debug, Default, Deserialize)]
pub struct UtilityModelsPatch {
    #[serde(default, deserialize_with = "present")]
    pub general: Option<Option<String>>,
    #[serde(default, deserialize_with = "present")]
    pub private: Option<Option<String>>,
    pub new_project_bots: Option<Section>,
    pub new_personal_bots: Option<Section>,
}

fn present<'de, D>(deserializer: D) -> Result<Option<Option<String>>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    Option::<String>::deserialize(deserializer).map(Some)
}

fn defaults_key(kind: BotKind) -> &'static str {
    match kind {
        BotKind::Project => NEW_PROJECT_BOT_PREF_KEY,
        BotKind::Personal => NEW_PERSONAL_BOT_PREF_KEY,
    }
}

/// The section a new bot of `kind` starts with.
pub(crate) fn default_section(state: &AppState, kind: BotKind) -> Section {
    let raw = state.db.get_preference(defaults_key(kind)).ok().flatten();
    raw.as_deref().map(Section::parse).unwrap_or_default()
}

fn view(state: &AppState) -> Result<UtilityModels, ServerError> {
    let general = state.db.get_preference(HANDOFF_MODEL_PREF_KEY)?;
    Ok(UtilityModels {
        general_off: general.is_none() && crate::utility_choice::chosen_default(state).is_none(),
        general,
        free_models: crate::onboarding::free_models(|id| state.model_is_available(id)),
        private: state.db.get_preference(PRIVATE_MODEL_PREF_KEY)?,
        new_project_bots: default_section(state, BotKind::Project),
        new_personal_bots: default_section(state, BotKind::Personal),
    })
}

/// The stored form of a model chosen for `section`, refused when unusable.
fn checked(state: &AppState, section: Section, raw: &str) -> Result<String, ServerError> {
    const WHAT: &str = "The utility model";
    require_api_model(raw, WHAT)?;
    let resolved = resolve_configured_model(state, Some(raw))
        .map_err(|err| ServerError::BadRequest(err.to_string()))?;
    require_api_model(&resolved, WHAT)?;
    if section == Section::Private && records_text(&resolved) {
        return Err(ServerError::BadRequest(
            "This free model records what it is sent, so it can't be the Private utility model."
                .into(),
        ));
    }
    Ok(resolved)
}

/// `GET /api/utility-models`.
pub async fn get_utility_models(
    State(state): State<AppState>,
) -> Result<Json<UtilityModels>, ServerError> {
    Ok(Json(view(&state)?))
}

/// `PUT /api/utility-models`. Nothing is saved unless every model is usable.
pub async fn put_utility_models(
    State(state): State<AppState>,
    Json(patch): Json<UtilityModelsPatch>,
) -> Result<Json<UtilityModels>, ServerError> {
    let mut models = Vec::new();
    for (section, key, value) in [
        (Section::General, HANDOFF_MODEL_PREF_KEY, patch.general),
        (Section::Private, PRIVATE_MODEL_PREF_KEY, patch.private),
    ] {
        let Some(value) = value else { continue };
        let value = value.as_deref().map(str::trim).filter(|v| !v.is_empty());
        let resolved = value.map(|raw| checked(&state, section, raw)).transpose()?;
        models.push((key, resolved));
    }
    for (key, model) in models {
        match model {
            Some(model) => state.db.set_preference(key, &model)?,
            None => state.db.delete_preference(key)?,
        };
    }
    for (kind, section) in [
        (BotKind::Project, patch.new_project_bots),
        (BotKind::Personal, patch.new_personal_bots),
    ] {
        if let Some(section) = section {
            state
                .db
                .set_preference(defaults_key(kind), section.as_str())?;
        }
    }
    Ok(Json(view(&state)?))
}

#[cfg(test)]
#[path = "routes_utility_models_tests.rs"]
mod tests;
