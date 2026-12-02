//! `/api/memory/*` and `/api/memories/*` HTTP routes (same auth rules as `/api/sessions`).

use axum::Router;
use axum::body::Bytes;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Json, Response};
use axum::routing::{get, patch, post};
use serde::Deserialize;
use serde_json::{Value, json};
use tracing::warn;

use crate::AppState;
use crate::db_memories::{
    MemoryFilter, MemoryKind, MemoryPatch, MemoryScope, MemorySource, MemoryStatus, NewMemory,
    ReflectionTrigger,
};
use crate::dispatch_external::detect_external_engine;
use crate::error::ServerError;
use crate::memory_settings::ReflectionSettings;
use crate::reflection::{is_reflection_running, run_reflection};
use crate::reflection_scheduler::wake_reflection_scheduler;

enum MemoryError {
    InvalidInput(String),
    NotFound(String),
    Conflict(String),
    Internal(String),
}

impl MemoryError {
    fn code(&self) -> &'static str {
        match self {
            Self::InvalidInput(_) => "invalid_input",
            Self::NotFound(_) => "not_found",
            Self::Conflict(_) => "already_running",
            Self::Internal(_) => "internal",
        }
    }

    fn message(&self) -> &str {
        match self {
            Self::InvalidInput(m) | Self::NotFound(m) | Self::Conflict(m) | Self::Internal(m) => {
                m
            }
        }
    }
}

impl From<ServerError> for MemoryError {
    fn from(err: ServerError) -> Self {
        match err {
            ServerError::BadRequest(m) => Self::InvalidInput(m),
            ServerError::NotFoundProject(m) => Self::NotFound(m),
            other => Self::Internal(other.to_string()),
        }
    }
}

impl IntoResponse for MemoryError {
    fn into_response(self) -> Response {
        let status = match self {
            Self::InvalidInput(_) => StatusCode::BAD_REQUEST,
            Self::NotFound(_) => StatusCode::NOT_FOUND,
            Self::Conflict(_) => StatusCode::CONFLICT,
            Self::Internal(_) => StatusCode::INTERNAL_SERVER_ERROR,
        };
        (
            status,
            Json(json!({ "error": self.code(), "message": self.message() })),
        )
            .into_response()
    }
}

type ApiResult<T> = Result<T, MemoryError>;

/// Routes merged into the main router.
pub(crate) fn memory_routes() -> Router<AppState> {
    Router::new()
        .route("/api/memory/settings", get(get_settings).put(put_settings))
        .route("/api/memory/reflect", post(trigger_reflect))
        .route("/api/memory/runs", get(list_runs))
        .route("/api/memories", get(list_memories).post(create_memory))
        .route(
            "/api/memories/{id}",
            patch(update_memory).delete(delete_memory),
        )
}

fn parse_json_body<T: serde::de::DeserializeOwned>(body: &Bytes) -> ApiResult<T> {
    serde_json::from_slice::<T>(body)
        .map_err(|err| MemoryError::InvalidInput(format!("invalid JSON body: {err}")))
}

fn validate_reflection_model(model: Option<&str>) -> ApiResult<Option<String>> {
    let Some(trimmed) = model.map(str::trim).filter(|m| !m.is_empty()) else {
        return Ok(None);
    };
    if let Some(engine) = detect_external_engine(Some(trimmed), "", None) {
        return Err(MemoryError::InvalidInput(format!(
            "reflection model cannot use external CLI engine {} ({trimmed}); choose a direct provider model",
            engine.display_name()
        )));
    }
    Ok(Some(trimmed.to_string()))
}

async fn get_settings(State(state): State<AppState>) -> Json<ReflectionSettings> {
    Json(ReflectionSettings::load(&state.db))
}

async fn put_settings(
    State(state): State<AppState>,
    body: Bytes,
) -> ApiResult<Json<ReflectionSettings>> {
    let mut settings: ReflectionSettings = parse_json_body(&body)?;
    settings.model = validate_reflection_model(settings.model.as_deref())?;
    settings.save(&state.db)?;
    wake_reflection_scheduler();
    Ok(Json(settings))
}

async fn trigger_reflect(State(state): State<AppState>) -> ApiResult<(StatusCode, Json<Value>)> {
    let settings = ReflectionSettings::load(&state.db);
    let model = validate_reflection_model(settings.model.as_deref())?;
    if model.is_none() {
        return Err(MemoryError::InvalidInput(
            "reflection model is not configured".into(),
        ));
    }
    if is_reflection_running() {
        return Err(MemoryError::Conflict(
            "reflection run already in progress".into(),
        ));
    }
    tokio::spawn(async move {
        if let Err(err) = run_reflection(&state, ReflectionTrigger::Manual).await {
            warn!(%err, "manual memory reflection run failed");
        }
    });
    Ok((StatusCode::ACCEPTED, Json(json!({ "started": true }))))
}

#[derive(Deserialize, Default)]
struct RunsQuery {
    #[serde(default)]
    limit: Option<u32>,
}

async fn list_runs(
    State(state): State<AppState>,
    Query(query): Query<RunsQuery>,
) -> ApiResult<Json<Value>> {
    let limit = query.limit.unwrap_or(20).clamp(1, 200);
    let runs = state.db.list_reflection_runs(limit)?;
    Ok(Json(json!({ "runs": runs })))
}

#[derive(Deserialize, Default)]
struct MemoriesQuery {
    #[serde(default)]
    scope: Option<String>,
    #[serde(default)]
    project_id: Option<String>,
    #[serde(default)]
    status: Option<String>,
    #[serde(default)]
    kind: Option<String>,
    #[serde(default)]
    q: Option<String>,
    #[serde(default)]
    limit: Option<u32>,
    #[serde(default)]
    offset: Option<u32>,
}

async fn list_memories(
    State(state): State<AppState>,
    Query(query): Query<MemoriesQuery>,
) -> ApiResult<Json<Value>> {
    let project_id = query.project_id.filter(|s| !s.is_empty());
    if let Some(q) = query.q.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        let limit = query.limit.unwrap_or(50).clamp(1, 200);
        let memories = state.db.search_memories(q, project_id.as_deref(), limit)?;
        return Ok(Json(json!({ "memories": memories })));
    }

    let scope = query
        .scope
        .as_deref()
        .filter(|s| !s.is_empty())
        .map(MemoryScope::parse)
        .transpose()?;
    let statuses = query
        .status
        .as_deref()
        .filter(|s| !s.is_empty())
        .map(|raw| {
            raw.split(',')
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(MemoryStatus::parse)
                .collect::<Result<Vec<_>, _>>()
        })
        .transpose()?
        .unwrap_or_default();
    let kind = query
        .kind
        .as_deref()
        .filter(|s| !s.is_empty())
        .map(MemoryKind::parse)
        .transpose()?;

    let filter = MemoryFilter {
        scope,
        project_id,
        include_global: false,
        statuses,
        kind,
        limit: query.limit.unwrap_or(100).clamp(1, 500),
        offset: query.offset.unwrap_or(0),
    };
    let memories = state.db.list_memories(&filter)?;
    Ok(Json(json!({ "memories": memories })))
}

#[derive(Deserialize)]
struct CreateMemoryBody {
    #[serde(default)]
    scope: Option<MemoryScope>,
    #[serde(default)]
    project_id: Option<String>,
    #[serde(default)]
    kind: Option<MemoryKind>,
    content: String,
}

async fn create_memory(
    State(state): State<AppState>,
    body: Bytes,
) -> ApiResult<(StatusCode, Json<Value>)> {
    let payload: CreateMemoryBody = parse_json_body(&body)?;
    let content = payload.content.trim().to_string();
    if content.is_empty() {
        return Err(MemoryError::InvalidInput(
            "memory content must be non-empty".into(),
        ));
    }
    let project_id = payload.project_id.filter(|s| !s.trim().is_empty());
    let scope = payload.scope.unwrap_or(if project_id.is_some() {
        MemoryScope::Project
    } else {
        MemoryScope::Global
    });
    let record = state.db.insert_memory(NewMemory {
        scope,
        project_id,
        kind: payload.kind.unwrap_or(MemoryKind::Other),
        content,
        evidence_json: "[]".to_string(),
        confidence: 1.0,
        status: MemoryStatus::Active,
        source: MemorySource::User,
    })?;
    Ok((StatusCode::CREATED, Json(json!(record))))
}

#[derive(Deserialize, Default)]
struct UpdateMemoryBody {
    #[serde(default)]
    content: Option<String>,
    #[serde(default)]
    kind: Option<MemoryKind>,
    #[serde(default)]
    status: Option<MemoryStatus>,
}

async fn update_memory(
    State(state): State<AppState>,
    Path(id): Path<String>,
    body: Bytes,
) -> ApiResult<Json<Value>> {
    let payload: UpdateMemoryBody = parse_json_body(&body)?;
    let content = match payload.content {
        Some(raw) => {
            let trimmed = raw.trim().to_string();
            if trimmed.is_empty() {
                return Err(MemoryError::InvalidInput(
                    "memory content must be non-empty".into(),
                ));
            }
            Some(trimmed)
        }
        None => None,
    };
    let patch = MemoryPatch {
        content,
        kind: payload.kind,
        status: payload.status,
        ..Default::default()
    };
    let Some(record) = state.db.update_memory(&id, patch)? else {
        return Err(MemoryError::NotFound(format!("memory not found: {id}")));
    };
    Ok(Json(json!(record)))
}

async fn delete_memory(State(state): State<AppState>, Path(id): Path<String>) -> ApiResult<StatusCode> {
    if state.db.delete_memory(&id)? {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(MemoryError::NotFound(format!("memory not found: {id}")))
    }
}

#[cfg(test)]
#[path = "routes_memory_tests.rs"]
mod tests;
