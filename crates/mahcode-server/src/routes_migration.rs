//! HTTP preflight endpoint for cross-engine session migrations.
//!
//! `GET /api/sessions/{id}/migration-preview?model=<model_id>` reports whether
//! switching to `<model_id>` crosses engines, how many messages exist and how
//! many fit within [`crate::engine_migration::MIGRATION_MAX_CHARS`], and any
//! remembered [`MigrationStrategy`] for the session. This is strictly a dry
//! run: it performs no database writes and no provider calls.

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
use crate::dispatch_external::detect_external_engine;
use crate::dispatch_handoff::MIGRATION_SUMMARY_MODEL_PREF_KEY;
use crate::engine_bridge_summary::{resolve_bridge_model, resolve_remembered_summary_model};
use crate::engine_migration::{
    MIGRATION_MAX_CHARS, engine_display, portable_context_from_records,
};
use crate::engine_prompt::model_display_label;
use crate::error::ServerError;

#[derive(Deserialize)]
pub(crate) struct MigrationPreviewQuery {
    #[serde(default)]
    pub model: Option<String>,
}

/// Response returned by `GET /api/sessions/{id}/migration-preview`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct MigrationPreviewResponse {
    pub required: bool,
    pub from: String,
    pub from_key: String,
    pub to: String,
    pub to_key: String,
    pub model_label: String,
    pub messages: usize,
    pub carried: usize,
    pub omitted: usize,
    pub fits: bool,
    pub remembered: Option<MigrationStrategy>,
    pub remembered_model: Option<String>,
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
        if detect_external_engine(Some(model), &session.agent, None).is_some() {
            return Err(ServerError::BadRequest(format!(
                "migration_summary_model must be a native model, not an external engine model: {model}"
            )));
        }
        state.db.set_preference(MIGRATION_SUMMARY_MODEL_PREF_KEY, model)?;
        state
            .db
            .set_migration_summary_model(&session.id, Some(model))?;
        session.migration_summary_model = Some(model.to_string());
    }
    if let Some(strategy) = strategy {
        state.db.set_migration_strategy(&session.id, Some(strategy))?;
        session.migration_strategy = Some(strategy.as_str().to_string());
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

    let to_key = detect_external_engine(Some(model), &session.agent, None)
        .map(|e| e.key())
        .unwrap_or("native");
    let to = engine_display(to_key).to_string();
    let model_label = model_display_label(&state, model);
    let remembered = session
        .migration_strategy
        .as_deref()
        .and_then(|s| s.parse::<MigrationStrategy>().ok());
    let remembered_model = resolve_remembered_summary_model(&state, Some(&session));
    let summary_available = resolve_bridge_model(&state, Some(&session)).is_some();

    let Some(from_key) = session.last_engine.as_deref() else {
        return Ok(Json(MigrationPreviewResponse {
            required: false,
            from: String::new(),
            from_key: String::new(),
            to,
            to_key: to_key.to_string(),
            model_label,
            messages: 0,
            carried: 0,
            omitted: 0,
            fits: true,
            remembered,
            remembered_model,
            summary_available,
        }));
    };

    let from = engine_display(from_key).to_string();
    if from_key == to_key {
        return Ok(Json(MigrationPreviewResponse {
            required: false,
            from,
            from_key: from_key.to_string(),
            to,
            to_key: to_key.to_string(),
            model_label,
            messages: 0,
            carried: 0,
            omitted: 0,
            fits: true,
            remembered,
            remembered_model,
            summary_available,
        }));
    }

    let messages = state.db.list_messages(&session_id)?;
    if messages.is_empty() {
        return Ok(Json(MigrationPreviewResponse {
            required: false,
            from,
            from_key: from_key.to_string(),
            to,
            to_key: to_key.to_string(),
            model_label,
            messages: 0,
            carried: 0,
            omitted: 0,
            fits: true,
            remembered,
            remembered_model,
            summary_available,
        }));
    }

    let tool_calls = state.db.list_tool_calls(&session_id).unwrap_or_default();
    let total = messages.len();
    let messages = crate::engine_checkpoint::with_bot_checkpoint(&state, session_id, messages);
    let (carried, omitted, fits) = match portable_context_from_records(
        &messages,
        &tool_calls,
        &crate::automated_messages::senders(&state.db, session_id),
        "",
        MIGRATION_MAX_CHARS,
    ) {
        Some(ctx) => (ctx.included, ctx.omitted, !ctx.truncated),
        None => (0, 0, true),
    };

    Ok(Json(MigrationPreviewResponse {
        required: true,
        from,
        from_key: from_key.to_string(),
        to,
        to_key: to_key.to_string(),
        model_label,
        messages: total,
        carried,
        omitted,
        fits,
        remembered,
        remembered_model,
        summary_available,
    }))
}

#[cfg(test)]
#[path = "routes_migration_tests.rs"]
mod routes_migration_tests;
