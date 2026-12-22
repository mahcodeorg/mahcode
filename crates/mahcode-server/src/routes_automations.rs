//! `/api/automations` HTTP routes (legacy `/api` namespace; same auth rules
//! as `/api/sessions`). Errors are `{error, message}` with `error` one of
//! `invalid_schedule`, `invalid_input`, `not_found`, `internal`.

use axum::Router;
use axum::body::Bytes;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Json, Response};
use axum::routing::{get, post};
use chrono::Utc;
use serde::Deserialize;
use serde_json::{Map, Value, json};

use crate::AppState;
use crate::automations::{self, AutomationError};

impl IntoResponse for AutomationError {
    fn into_response(self) -> Response {
        let status = match self {
            Self::InvalidSchedule(_) | Self::InvalidInput(_) => StatusCode::BAD_REQUEST,
            Self::NotFound(_) => StatusCode::NOT_FOUND,
            Self::Internal(_) => StatusCode::INTERNAL_SERVER_ERROR,
        };
        (status, Json(json!({ "error": self.code(), "message": self.message() }))).into_response()
    }
}

type ApiResult<T> = Result<T, AutomationError>;

/// Routes merged into the main router.
pub(crate) fn automation_routes() -> Router<AppState> {
    Router::new()
        .route("/api/automations", get(list).post(create))
        .route("/api/automations/preview", post(preview))
        .route("/api/automations/{id}", get(get_one).patch(update).delete(delete))
        .route("/api/automations/{id}/run", post(run))
        .route("/api/automations/{id}/runs", get(runs))
}

fn body_object(body: &Bytes) -> ApiResult<Map<String, Value>> {
    if body.is_empty() {
        return Ok(Map::new());
    }
    match serde_json::from_slice::<Value>(body) {
        Ok(Value::Object(map)) => Ok(map),
        Ok(_) => Err(AutomationError::InvalidInput("request body must be a JSON object".into())),
        Err(error) => Err(AutomationError::InvalidInput(format!("invalid JSON body: {error}"))),
    }
}

#[derive(Deserialize, Default)]
struct ListQuery {
    #[serde(default)]
    project_id: Option<String>,
    #[serde(default)]
    target_bot_id: Option<String>,
}

async fn list(State(state): State<AppState>, Query(query): Query<ListQuery>) -> ApiResult<Json<Value>> {
    let project = query.project_id.as_deref().filter(|id| !id.is_empty());
    let target_bot = query.target_bot_id.as_deref().filter(|id| !id.is_empty());
    let records = match target_bot {
        Some(bot_id) => state
            .db
            .list_automations_for_bot(bot_id)?
            .into_iter()
            .filter(|record| project.is_none_or(|pid| record.project_id == pid))
            .collect(),
        None => state.db.list_automations(project)?,
    };
    let items = records.iter().map(|record| automations::view(&state, record)).collect::<Vec<_>>();
    Ok(Json(json!({ "automations": items })))
}

async fn create(State(state): State<AppState>, body: Bytes) -> ApiResult<(StatusCode, Json<Value>)> {
    let patch = automations::parse_patch(&body_object(&body)?, false, &[])?;
    let record = automations::create(&state, patch, Utc::now())?;
    Ok((StatusCode::CREATED, Json(automations::view(&state, &record))))
}

async fn get_one(State(state): State<AppState>, Path(id): Path<String>) -> ApiResult<Json<Value>> {
    let record = automations::get(&state, &id)?;
    Ok(Json(automations::view(&state, &record)))
}

async fn update(State(state): State<AppState>, Path(id): Path<String>, body: Bytes) -> ApiResult<Json<Value>> {
    let patch = automations::parse_patch(&body_object(&body)?, false, &[])?;
    let record = automations::update(&state, &id, patch, Utc::now())?;
    Ok(Json(automations::view(&state, &record)))
}

async fn delete(State(state): State<AppState>, Path(id): Path<String>) -> ApiResult<StatusCode> {
    automations::delete(&state, &id)?;
    Ok(StatusCode::NO_CONTENT)
}

async fn run(State(state): State<AppState>, Path(id): Path<String>) -> ApiResult<(StatusCode, Json<Value>)> {
    let run = crate::automation_runner::run_now(&state, &id, Utc::now())?;
    Ok((StatusCode::ACCEPTED, Json(json!({ "run": automations::run_view(&run) }))))
}

#[derive(Deserialize, Default)]
struct RunsQuery {
    #[serde(default)]
    limit: Option<usize>,
}

async fn runs(State(state): State<AppState>, Path(id): Path<String>, Query(query): Query<RunsQuery>) -> ApiResult<Json<Value>> {
    automations::get(&state, &id)?;
    let limit = query.limit.unwrap_or(20).clamp(1, 100);
    let runs = state.db.list_automation_runs(&id, limit)?;
    Ok(Json(json!({ "runs": runs.iter().map(automations::run_view).collect::<Vec<_>>() })))
}

async fn preview(body: Bytes) -> ApiResult<Json<Value>> {
    let body = body_object(&body)?;
    Ok(Json(automations::preview(body.get("schedule"), Utc::now())))
}

#[cfg(test)]
#[path = "routes_automations_tests.rs"]
mod tests;
