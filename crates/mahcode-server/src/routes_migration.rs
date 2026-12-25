//! HTTP preflight for switching a chat to a model that runs elsewhere.
//!
//! `GET /api/sessions/{id}/migration-preview?model=<model_id>` reports whether
//! the person has to choose (`required`), using the same measurement as the
//! turn itself ([`crate::engine_switch`]). A dry run: no writes, no provider
//! calls.

use std::str::FromStr;

use axum::{
    Router,
    extract::{Path, Query, State},
    response::Json,
    routing::get,
};
use mahcode_core::{MigrationStrategy, SessionId};
use serde::{Deserialize, Serialize};

use crate::AppState;
use crate::db::SessionRecord;
use crate::dispatch_handoff::MIGRATION_SUMMARY_MODEL_PREF_KEY;
use crate::engine_migration::engine_display;
use crate::engine_prompt::model_display_label;
use crate::error::ServerError;

#[derive(Deserialize)]
pub(crate) struct MigrationPreviewQuery {
    #[serde(default)]
    pub model: Option<String>,
}

/// Response returned by `GET /api/sessions/{id}/migration-preview`.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct MigrationPreviewResponse {
    /// The person has to choose before the message is sent.
    pub required: bool,
    pub from: String,
    pub from_key: String,
    pub to: String,
    pub to_key: String,
    pub model_label: String,
    /// Messages the new model would receive with nothing left out.
    pub messages: usize,
    /// How many of them "continue as is" hands over.
    pub carried: usize,
    /// And how many it leaves out.
    pub omitted: usize,
    pub fits: bool,
    /// A model can write the summary.
    pub summary_available: bool,
}

pub(crate) fn router() -> Router<AppState> {
    Router::new().route(
        "/api/sessions/{id}/migration-preview",
        get(get_migration_preview),
    )
}

/// Validate and persist `migration_strategy` and `migration_summary_model`
/// from `PATCH /api/sessions/{id}`.
pub(crate) fn apply_migration_patch(
    state: &AppState,
    session: &mut SessionRecord,
    strategy: Option<MigrationStrategy>,
    summary_model: Option<&str>,
) -> Result<(), ServerError> {
    if let Some(raw_model) = summary_model {
        let model = raw_model.trim();
        if model.is_empty() {
            return Err(ServerError::BadRequest(
                "migration_summary_model must not be empty".to_string(),
            ));
        }
        if !state.model_is_available(model) {
            return Err(ServerError::BadRequest(format!(
                "migration_summary_model is not configured: {model}"
            )));
        }
        crate::utility_model::require_api_model(model, "migration_summary_model")?;
        state.db.set_preference(MIGRATION_SUMMARY_MODEL_PREF_KEY, model)?;
        state
            .db
            .set_migration_summary_model(&session.id, Some(model))?;
        session.migration_summary_model = Some(model.to_string());
    }
    if let Some(strategy) = strategy {
        state.db.set_migration_strategy(&session.id, Some(strategy))?;
        session.migration_strategy = Some(strategy.as_str().to_string());
        crate::engine_switch::remember_choice(state, session, strategy)?;
    }
    Ok(())
}

async fn get_migration_preview(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(query): Query<MigrationPreviewQuery>,
) -> Result<Json<MigrationPreviewResponse>, ServerError> {
    let session_id = SessionId::from_str(&id)
        .map_err(|_| ServerError::BadRequest(format!("invalid session id: {id}")))?;
    let session = state
        .db
        .get_session(&session_id)?
        .ok_or_else(|| ServerError::NotFoundSession(id.clone()))?;

    let model = query
        .model
        .as_deref()
        .map(str::trim)
        .filter(|m| !m.is_empty())
        .ok_or_else(|| ServerError::BadRequest("missing model query parameter".to_string()))?;

    if !state.model_is_available(model) {
        return Err(ServerError::BadRequest(format!(
            "model is not configured: {model}"
        )));
    }

    let to_key = crate::engine_switch::engine_key(&session, Some(model));
    let mut preview = MigrationPreviewResponse {
        to: engine_display(to_key).to_string(),
        to_key: to_key.to_string(),
        model_label: model_display_label(&state, model),
        fits: true,
        summary_available: crate::engine_switch::summary_model(&state, session_id).is_some(),
        ..Default::default()
    };
    if let Some(from_key) = session.last_engine.as_deref() {
        preview.from = engine_display(from_key).to_string();
        preview.from_key = from_key.to_string();
    }
    // Already chosen, or being summarized: nothing left to ask.
    let decided = crate::migration_state::active_migration(&state, &session_id).is_some()
        || crate::engine_switch::pending_choice(&state, session_id, to_key).is_some();
    if let Some(switch) = crate::engine_switch::assess(&state, &session, model, "", 0) {
        preview.required = switch.too_large() && !decided;
        preview.messages = switch.messages;
        preview.carried = switch.carried;
        preview.omitted = switch.omitted;
        preview.fits = switch.omitted == 0;
    }
    Ok(Json(preview))
}

#[cfg(test)]
#[path = "routes_migration_tests.rs"]
mod routes_migration_tests;
