//! Axum REST API routes and the HTTP application router.
//!
//! [`build_router`] assembles an [`axum::Router`] from [`AppState`] and
//! registers every REST endpoint: health, projects, sessions, messages,
//! JSONL transcripts, session cancellation, overseer runs, and the
//! model/agent registry.
//!
//! Every handler returns `Result<T, ServerError>`; [`ServerError`]s are
//! mapped to HTTP status codes by the [`IntoResponse`] implementation
//! below (`404` for not-found, `409` for duplicate project path, `400` for
//! malformed input, `500` otherwise), so the `?` operator works directly
//! in handlers.

use std::collections::{BTreeMap, HashMap};
use std::str::FromStr;
use std::sync::{Arc, RwLock};

use axum::{
    Router,
    body::Body,
    extract::{Path, Query, State},
    http::{HeaderValue, StatusCode, header::CONTENT_TYPE},
    response::{IntoResponse, Json, Response},
    routing::{get, post},
};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use tower_http::cors::CorsLayer;
use uuid::Uuid;

use crate::error::ServerError;
use crate::mcp::mcp_handler;
use crate::web_provider::{
    CrawlRequest, FetchRequest, ProviderStatus, ScreenshotRequest, SearchRequest, WebProvider,
};
use crate::web_tools::{cap_fetch_response, status_json, validate_web_url};
use crate::ws::ws_handler;
use crate::{
    Database, MessageRecord, OverseerRunRecord, ProjectRecord, SessionRecord, TranscriptEntry,
    TranscriptManager, assets::static_handler, permissions::PermissionCoordinator,
};
use mahcode_agent::{CancellationToken, SkillRegistry, SteerInput};
use mahcode_core::{EventBus, Session, SessionId, SessionStatus};
use mahcode_provider::{DiscoveredModel, LlmProvider, discover_opencode_free_models};
use mahcode_tools::todo::TodoTool;

// ---------------------------------------------------------------------------
// Application state
// ---------------------------------------------------------------------------

/// Shared state for every HTTP handler.
///
/// `provider` and `event_bus` are runtime handles. The model registry and
/// optional default are copied from the CLI's resolved config. `wirellm_url`/
/// `wirellm_key` carry explicitly configured gateway connection details.
#[derive(Clone)]
pub struct AppState {
    pub db: Arc<Database>,
    pub transcript_mgr: Arc<TranscriptManager>,
    pub active_cancellations: Arc<RwLock<HashMap<SessionId, CancellationToken>>>,
    /// In-memory todo tools shared by every turn in a session.
    pub todo_tools: Arc<RwLock<HashMap<SessionId, TodoTool>>>,
    /// Live user-input channels for running turns, used by the steer command.
    pub active_steers: Arc<RwLock<HashMap<SessionId, ActiveSteerSession>>>,
    /// Permission request broker shared by filesystem tools and WebSocket clients.
    pub permission_service: Arc<PermissionCoordinator>,
    /// Optional LLM provider handle. Stored behind `Arc<dyn LlmProvider>`;
    /// `Arc` is `Clone` for any `T` (refcount bump only), so [`AppState`]
    /// derives `Clone` fine, which axum's [`State`] extractor requires.
    pub provider: Option<Arc<dyn LlmProvider>>,
    /// Configured base URL of the WireLLM-compatible gateway, if any.
    pub wirellm_url: Option<String>,
    /// Configured API key for the WireLLM gateway, if any.
    pub wirellm_key: Option<String>,
    /// Models explicitly declared in the user's configuration.
    pub models: BTreeMap<String, ConfiguredModel>,
    /// Last-known-good OpenCode free-model catalog, refreshed on CLI startup.
    pub discovered_models: Arc<RwLock<BTreeMap<String, DiscoveredModel>>>,
    /// Optional default model; guaranteed to name an entry in `models`.
    pub default_model: Option<String>,
    /// Maximum retries after the initial transient provider failure.
    pub max_provider_retries: usize,
    pub event_bus: EventBus,
    /// Private managed web provider; only Mahcode-owned wrappers expose it.
    pub web_provider: Arc<WebProvider>,
}

impl AppState {
    /// Returns the session's shared todo tool, creating its checklist on the
    /// first turn. Cloned tools share the same underlying todo store.
    pub fn todo_tool_for_session(&self, session_id: &SessionId) -> TodoTool {
        self.todo_tools
            .write()
            .expect("todo tool map lock poisoned")
            .entry(*session_id)
            .or_default()
            .clone()
    }

    /// Whether a model ID is configured locally or present in a discovered catalog.
    pub fn model_is_available(&self, id: &str) -> bool {
        self.models.contains_key(id)
            || self
                .discovered_models
                .read()
                .expect("discovered model catalog lock poisoned")
                .contains_key(id)
    }

    /// Return every configured and discovered model ID, sorted and deduplicated.
    pub fn available_model_ids(&self) -> Vec<String> {
        let mut ids: Vec<String> = self.models.keys().cloned().collect();
        ids.extend(
            self.discovered_models
                .read()
                .expect("discovered model catalog lock poisoned")
                .keys()
                .cloned(),
        );
        ids.sort();
        ids.dedup();
        ids
    }

    /// Look up a discovered OpenCode model by its public `opencode/<id>` ID.
    pub fn discovered_model(&self, id: &str) -> Option<DiscoveredModel> {
        self.discovered_models
            .read()
            .expect("discovered model catalog lock poisoned")
            .get(id)
            .cloned()
    }
}
/// Live input channel and skill catalog for one running session.
#[derive(Clone)]
pub struct ActiveSteerSession {
    pub sender: tokio::sync::mpsc::UnboundedSender<SteerInput>,
    pub skills: SkillRegistry,
}

// ---------------------------------------------------------------------------
// Router
// ---------------------------------------------------------------------------

/// Build the Axum HTTP application router from shared [`AppState`].
///
/// All REST endpoints live under `/api`; every other request falls back to
/// [`static_handler`], which serves embedded Web UI assets with SPA fallback
/// (or the built-in status page when no bundle is embedded). Unknown
/// `/api/*` paths keep returning `404 Not Found`.
pub fn build_router(state: AppState) -> Router {
    Router::new()
        .route("/api/health", get(health))
        .route("/api/projects", get(list_projects).post(create_project))
        .route("/api/projects/{id}", get(get_project))
        .route("/api/sessions", get(list_sessions).post(create_session))
        .route(
            "/api/sessions/{id}",
            get(get_session)
                .patch(update_session)
                .delete(delete_session),
        )
        .route("/api/sessions/{id}/messages", get(list_messages))
        .route("/api/sessions/{id}/transcript", get(get_transcript))
        .route("/api/sessions/{id}/cancel", post(cancel_session))
        .route("/api/sessions/{id}/overseer/runs", get(list_overseer_runs))
        .route("/api/sessions/{id}/skills", get(list_session_skills))
        .route("/api/models", get(list_models))
        .route("/api/models/refresh", post(refresh_models))
        .route("/api/web/status", get(web_status))
        .route("/api/web/search", post(web_search))
        .route("/api/web/fetch", post(web_fetch))
        .route("/api/web/crawl", post(web_crawl))
        .route("/api/web/screenshot", post(web_screenshot))
        .route("/api/agents", get(list_agents))
        .route("/api/ws", get(ws_handler))
        .route("/api/mcp", post(mcp_handler))
        // Non-API requests (e.g. the Web UI's client-router paths such as
        // `/sessions/123`) are served by the static asset handler.
        .fallback(static_handler)
        .layer(CorsLayer::permissive())
        .with_state(state)
}

const WEB_QUERY_MAX_CHARS: usize = 4_000;
const WEB_RESULT_MAX: u32 = 10;
const WEB_FETCH_MAX_CHARS: usize = 40_000;
const WEB_FETCH_MAX_OFFSET: usize = 2_000_000;
const WEB_CRAWL_MAX_PAGES: u32 = 10;
const WEB_CURSOR_MAX_CHARS: usize = 4_096;

pub(crate) fn normalized_search_results(
    results: &[serde_json::Value],
    metadata: &serde_json::Value,
) -> Vec<serde_json::Value> {
    results
        .iter()
        .map(|item| {
            let mut normalized = serde_json::Map::new();
            for field in ["title", "url", "snippet"] {
                normalized.insert(
                    field.to_string(),
                    item.get(field).cloned().unwrap_or(serde_json::Value::Null),
                );
            }

            let source = item
                .get("source_type")
                .or_else(|| item.get("source"))
                .filter(|value| !value.is_null())
                .or_else(|| {
                    let url = item.get("url").and_then(serde_json::Value::as_str)?;
                    metadata
                        .get("results")?
                        .as_array()?
                        .iter()
                        .find(|candidate| {
                            candidate
                                .get("url")
                                .or_else(|| candidate.get("link"))
                                .and_then(serde_json::Value::as_str)
                                == Some(url)
                        })
                        .and_then(|candidate| {
                            candidate
                                .get("source_type")
                                .or_else(|| candidate.get("source"))
                                .or_else(|| candidate.get("engine"))
                                .or_else(|| candidate.get("provider"))
                        })
                        .filter(|value| !value.is_null())
                });
            if let Some(source) = source {
                normalized.insert("source_type".to_string(), source.clone());
            }
            for field in ["score", "consensus"] {
                if let Some(value) = item.get(field).filter(|value| !value.is_null()) {
                    normalized.insert(field.to_string(), value.clone());
                }
            }
            serde_json::Value::Object(normalized)
        })
        .collect()
}

pub(crate) fn normalized_web_fetch_response(
    raw: serde_json::Value,
    requested_url: String,
) -> serde_json::Value {
    let metadata = raw
        .get("metadata")
        .cloned()
        .unwrap_or(serde_json::Value::Null);
    let complete = raw
        .get("content_complete")
        .and_then(serde_json::Value::as_bool)
        .or_else(|| {
            raw.get("partial")
                .and_then(serde_json::Value::as_bool)
                .map(|partial| !partial)
        })
        .unwrap_or(false);
    let warnings = raw
        .get("warnings")
        .filter(|value| !value.is_null())
        .or_else(|| metadata.get("warnings"))
        .and_then(serde_json::Value::as_array)
        .cloned()
        .unwrap_or_default();
    let mut response = serde_json::json!({
        "url": raw.get("url").filter(|value| !value.is_null()).cloned().unwrap_or_else(|| serde_json::json!(requested_url)),
        "title": raw.get("title").cloned().unwrap_or(serde_json::Value::Null),
        "content": raw.get("markdown").or_else(|| raw.get("content")).cloned().unwrap_or_default(),
        "content_complete": complete,
        "read_status": raw.get("read_status").filter(|value| !value.is_null()).cloned().unwrap_or_else(|| serde_json::json!(if complete {"complete"} else {"partial"})),
        "warnings": warnings,
    });
    for field in ["next_offset", "next_cursor"] {
        if let Some(value) = raw.get(field).filter(|value| !value.is_null()) {
            response[field] = value.clone();
        }
    }
    response
}

#[derive(Deserialize)]
struct WebSearchRequest {
    query: String,
    limit: Option<u32>,
}

#[derive(Deserialize)]
struct WebFetchRequest {
    url: String,
    offset: Option<usize>,
    max_chars: Option<usize>,
    next_cursor: Option<String>,
}

#[derive(Deserialize)]
struct WebCrawlRequest {
    url: String,
    max_pages: Option<u32>,
}

#[derive(Deserialize)]
struct WebScreenshotRequest {
    url: String,
    full_page: Option<bool>,
}

async fn web_status(State(state): State<AppState>) -> Json<serde_json::Value> {
    Json(status_json(state.web_provider.status().await))
}

async fn web_search(
    State(state): State<AppState>,
    Json(payload): Json<WebSearchRequest>,
) -> Response {
    let query = payload.query.trim();
    if query.is_empty() || query.chars().count() > WEB_QUERY_MAX_CHARS {
        return web_error(
            StatusCode::BAD_REQUEST,
            format!("query must contain 1 to {WEB_QUERY_MAX_CHARS} characters"),
        );
    }
    let limit = payload.limit.unwrap_or(7);
    if !(1..=WEB_RESULT_MAX).contains(&limit) {
        return web_error(
            StatusCode::BAD_REQUEST,
            format!("limit must be between 1 and {WEB_RESULT_MAX}"),
        );
    }
    match state
        .web_provider
        .search(SearchRequest {
            query: query.to_string(),
            limit: Some(limit),
            cursor: None,
        })
        .await
    {
        Ok(response) => {
            let raw = serde_json::to_value(response).unwrap_or_default();
            let results = raw
                .get("results")
                .and_then(|value| value.as_array())
                .cloned()
                .unwrap_or_default();
            let metadata = raw.get("metadata").cloned().unwrap_or_default();
            let results = normalized_search_results(&results, &metadata);
            let unavailable_sources = metadata
                .get("unavailable_sources")
                .and_then(|value| value.as_array())
                .cloned()
                .unwrap_or_default();
            let degraded = raw
                .get("degraded")
                .and_then(|value| value.as_bool())
                .or_else(|| metadata.get("degraded").and_then(|value| value.as_bool()))
                .unwrap_or(!unavailable_sources.is_empty());
            let mut warnings = raw
                .get("warnings")
                .or_else(|| metadata.get("warnings"))
                .and_then(|value| value.as_array())
                .cloned()
                .unwrap_or_default()
                .into_iter()
                .map(|warning| {
                    warning
                        .as_str()
                        .map(str::to_owned)
                        .unwrap_or_else(|| warning.to_string())
                })
                .collect::<Vec<_>>();
            if warnings.is_empty() && degraded {
                warnings.push("Some search sources were unavailable.".to_string());
            }
            Json(serde_json::json!({"query":query,"results":results,"degraded":degraded,"warnings":warnings})).into_response()
        }
        Err(error) => web_provider_error(&state.web_provider, error).await,
    }
}

async fn web_fetch(
    State(state): State<AppState>,
    Json(payload): Json<WebFetchRequest>,
) -> Response {
    if let Err(error) = validate_web_url(&payload.url).await {
        return web_error(StatusCode::BAD_REQUEST, error);
    }
    let offset = payload.offset.unwrap_or(0);
    let max_chars = payload.max_chars.unwrap_or(12_000);
    if offset > WEB_FETCH_MAX_OFFSET {
        return web_error(
            StatusCode::BAD_REQUEST,
            format!("offset must not exceed {WEB_FETCH_MAX_OFFSET}"),
        );
    }
    if !(1..=WEB_FETCH_MAX_CHARS).contains(&max_chars) {
        return web_error(
            StatusCode::BAD_REQUEST,
            format!("max_chars must be between 1 and {WEB_FETCH_MAX_CHARS}"),
        );
    }
    if payload
        .next_cursor
        .as_ref()
        .is_some_and(|cursor| cursor.chars().count() > WEB_CURSOR_MAX_CHARS)
    {
        return web_error(
            StatusCode::BAD_REQUEST,
            format!("next_cursor must not exceed {WEB_CURSOR_MAX_CHARS} characters"),
        );
    }
    let requested_url = payload.url.clone();
    match state
        .web_provider
        .fetch(FetchRequest {
            url: payload.url,
            offset: Some(offset),
            max_chars: Some(max_chars),
            cursor: payload.next_cursor,
        })
        .await
    {
        Ok(response) => {
            let response = cap_fetch_response(response, offset, max_chars);
            let raw = serde_json::to_value(response).unwrap_or_default();
            Json(normalized_web_fetch_response(raw, requested_url)).into_response()
        }
        Err(error) => web_provider_error(&state.web_provider, error).await,
    }
}

async fn web_crawl(
    State(state): State<AppState>,
    Json(payload): Json<WebCrawlRequest>,
) -> Response {
    if let Err(error) = validate_web_url(&payload.url).await {
        return web_error(StatusCode::BAD_REQUEST, error);
    }
    let max_pages = payload.max_pages.unwrap_or(5);
    if !(1..=WEB_CRAWL_MAX_PAGES).contains(&max_pages) {
        return web_error(
            StatusCode::BAD_REQUEST,
            format!("max_pages must be between 1 and {WEB_CRAWL_MAX_PAGES}"),
        );
    }
    match state
        .web_provider
        .crawl(CrawlRequest {
            url: payload.url,
            max_pages: Some(max_pages),
            cursor: None,
        })
        .await
    {
        Ok(response) => Json(serde_json::to_value(response).unwrap_or_default()).into_response(),
        Err(error) => web_provider_error(&state.web_provider, error).await,
    }
}

async fn web_screenshot(
    State(state): State<AppState>,
    Json(payload): Json<WebScreenshotRequest>,
) -> Response {
    if let Err(error) = validate_web_url(&payload.url).await {
        return web_error(StatusCode::BAD_REQUEST, error);
    }
    match state
        .web_provider
        .screenshot(ScreenshotRequest {
            url: payload.url,
            full_page: Some(payload.full_page.unwrap_or(false)),
        })
        .await
    {
        Ok(response) if response.mime_type == "image/png" => {
            let mut result = Response::new(Body::from(response.bytes));
            *result.status_mut() = StatusCode::OK;
            result
                .headers_mut()
                .insert(CONTENT_TYPE, HeaderValue::from_static("image/png"));
            result
        }
        Ok(_) => web_error(
            StatusCode::BAD_GATEWAY,
            "web screenshot provider returned a non-PNG image",
        ),
        Err(error) => web_provider_error(&state.web_provider, error).await,
    }
}

fn web_error(status: StatusCode, message: impl Into<String>) -> Response {
    (status, Json(serde_json::json!({"error":message.into()}))).into_response()
}

async fn web_provider_error(provider: &WebProvider, error: impl std::fmt::Display) -> Response {
    let status = provider.status().await;
    let (code, message) = match status {
        ProviderStatus::Installing => (
            StatusCode::SERVICE_UNAVAILABLE,
            "Web tools are still being installed. Try again shortly.".to_string(),
        ),
        ProviderStatus::Unavailable { reason } => (StatusCode::SERVICE_UNAVAILABLE, reason),
        ProviderStatus::Ready { .. } => (StatusCode::BAD_GATEWAY, error.to_string()),
    };
    web_error(code, message)
}

// ---------------------------------------------------------------------------
// Health
// ---------------------------------------------------------------------------

/// `GET /api/health` — liveness check returning the daemon version.
async fn health() -> impl IntoResponse {
    Json(HealthResponse {
        status: "ok".to_string(),
        version: env!("CARGO_PKG_VERSION").to_string(),
    })
}

#[derive(Serialize)]
pub struct HealthResponse {
    pub status: String,
    pub version: String,
}

// ---------------------------------------------------------------------------
// Projects
// ---------------------------------------------------------------------------

/// `GET /api/projects` — list every registered project, oldest first.
async fn list_projects(
    State(state): State<AppState>,
) -> Result<Json<Vec<ProjectRecord>>, ServerError> {
    let projects = state.db.list_projects()?;
    Ok(Json(projects))
}

/// `POST /api/projects` — register a new project.
async fn create_project(
    State(state): State<AppState>,
    Json(payload): Json<CreateProjectRequest>,
) -> Result<Json<ProjectRecord>, ServerError> {
    let project = ProjectRecord {
        id: Uuid::new_v4().to_string(),
        path: payload.path,
        name: payload.name,
        created_at: Utc::now(),
    };
    state.db.insert_project(&project)?;
    Ok(Json(project))
}

/// `GET /api/projects/:id` — get a single project by id.
async fn get_project(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<ProjectRecord>, ServerError> {
    match state.db.get_project_by_id(&id)? {
        Some(project) => Ok(Json(project)),
        None => Err(ServerError::NotFoundProject(id)),
    }
}

#[derive(Deserialize, Serialize)]
pub struct CreateProjectRequest {
    pub path: String,
    pub name: String,
}

// ---------------------------------------------------------------------------
// Sessions
// ---------------------------------------------------------------------------

/// Query parameters for `GET /api/sessions`.
#[derive(Deserialize, Default)]
pub struct SessionFilter {
    #[serde(default)]
    pub project_id: Option<String>,
    #[serde(default)]
    pub search: Option<String>,
}

/// `GET /api/sessions` — list sessions, optionally filtered by `project_id`
/// and a case-insensitive substring match on `search` against the title.
async fn list_sessions(
    State(state): State<AppState>,
    Query(filter): Query<SessionFilter>,
) -> Result<Json<Vec<crate::SessionRecord>>, ServerError> {
    let mut sessions = state.db.list_sessions(filter.project_id.as_deref())?;
    if let Some(search) = &filter.search {
        let term = search.to_lowercase();
        sessions.retain(|session| {
            session
                .title
                .as_ref()
                .is_some_and(|title| title.to_lowercase().contains(&term))
        });
    }
    Ok(Json(sessions))
}

/// `POST /api/sessions` — create a new session.
async fn create_session(
    State(state): State<AppState>,
    Json(payload): Json<CreateSessionRequest>,
) -> Result<Json<SessionRecord>, ServerError> {
    if state.db.get_project_by_id(&payload.project_id)?.is_none() {
        return Err(ServerError::NotFoundProject(payload.project_id.clone()));
    }

    let parent_session_id =
        match &payload.parent_session_id {
            Some(pid) => Some(SessionId::from_str(pid).map_err(|_| {
                ServerError::BadRequest(format!("invalid parent_session_id: {pid}"))
            })?),
            None => None,
        };

    let mut session = Session::new(&payload.agent, &payload.project_id, parent_session_id);
    // Creating a session only allocates an empty conversation. No model turn
    // has started yet, so clients must not render it as actively thinking.
    session.status = SessionStatus::Idle;
    session.title = payload.title;
    state.db.insert_session(&session)?;
    let record = state
        .db
        .get_session(&session.id)?
        .expect("newly inserted session must be readable");
    let _ = state
        .event_bus
        .publish(mahcode_core::SystemEvent::SessionCreated {
            session_id: session.id,
        });
    Ok(Json(record))
}

#[derive(Deserialize, Serialize, Default)]
pub struct CreateSessionRequest {
    pub project_id: String,
    pub agent: String,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub parent_session_id: Option<String>,
}

/// `GET /api/sessions/:id` — get a session by id.
async fn get_session(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<SessionRecord>, ServerError> {
    let session_id = parse_session_id(&id)?;
    match state.db.get_session(&session_id)? {
        Some(session) => Ok(Json(session)),
        None => Err(ServerError::NotFoundSession(id)),
    }
}

/// `PATCH /api/sessions/:id` — update user-editable session metadata.
async fn update_session(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(payload): Json<UpdateSessionRequest>,
) -> Result<Json<crate::SessionRecord>, ServerError> {
    let session_id = parse_session_id(&id)?;
    if payload.status.is_some() {
        return Err(ServerError::BadRequest(
            "session status is managed by the runtime".into(),
        ));
    }
    let mut session = match state.db.get_session(&session_id)? {
        Some(session) => session,
        None => return Err(ServerError::NotFoundSession(id.clone())),
    };
    if let Some(title) = payload.title {
        state
            .db
            .update_session_title(&session_id, Some(title.clone()))?;
        session.title = Some(title.clone());
        let _ = state
            .event_bus
            .publish(mahcode_core::SystemEvent::SessionRenamed { session_id, title });
    }
    if let Some(selected_model) = payload.selected_model.as_deref() {
        if !state.model_is_available(selected_model) {
            return Err(ServerError::BadRequest(format!(
                "selected_model is not configured: {selected_model}"
            )));
        }
        state
            .db
            .update_session_selected_model(&session_id, Some(selected_model))?;
        session.selected_model = Some(selected_model.to_string());
    }
    Ok(Json(session))
}

/// `DELETE /api/sessions/:id` — delete a session and everything it owns.
async fn delete_session(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<StatusCode, ServerError> {
    let session_id = parse_session_id(&id)?;
    state.db.delete_session(&session_id)?;
    state
        .todo_tools
        .write()
        .expect("todo tool map lock poisoned")
        .remove(&session_id);
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize, Serialize, Default)]
pub struct UpdateSessionRequest {
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub status: Option<SessionStatus>,
    #[serde(default)]
    pub selected_model: Option<String>,
}

// ---------------------------------------------------------------------------
// Messages & transcripts
// ---------------------------------------------------------------------------

/// `GET /api/sessions/:id/messages` — list persisted messages, oldest first.
async fn list_messages(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<Vec<MessageRecord>>, ServerError> {
    let session_id = parse_session_id(&id)?;
    if state.db.get_session(&session_id)?.is_none() {
        return Err(ServerError::NotFoundSession(id));
    }
    let messages = state.db.list_messages(&session_id)?;
    Ok(Json(messages))
}

/// `GET /api/sessions/:id/transcript` — read JSONL transcript steps.
async fn get_transcript(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<Vec<TranscriptEntry>>, ServerError> {
    let session_id = parse_session_id(&id)?;
    if state.db.get_session(&session_id)?.is_none() {
        return Err(ServerError::NotFoundSession(id));
    }
    let steps = state.transcript_mgr.read_steps(&session_id, None)?;
    Ok(Json(steps))
}

// ---------------------------------------------------------------------------
// Session control
// ---------------------------------------------------------------------------

/// `POST /api/sessions/:id/cancel` — request cancellation of the active
/// [`CancellationToken`] for the session, if one is registered.
async fn cancel_session(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<CancelResponse>, ServerError> {
    let session_id = parse_session_id(&id)?;
    let token = {
        let map = state
            .active_cancellations
            .read()
            .expect("cancellation lock poisoned");
        map.get(&session_id).cloned()
    };
    match token {
        Some(token) => {
            token.cancel();
            Ok(Json(CancelResponse {
                cancelled: true,
                session_id: id,
            }))
        }
        None => Err(ServerError::NotFoundSession(id)),
    }
}

#[derive(Serialize)]
pub struct CancelResponse {
    pub cancelled: bool,
    pub session_id: String,
}

// ---------------------------------------------------------------------------
// Overseer runs
// ---------------------------------------------------------------------------

/// Query parameters for `GET /api/sessions/:id/overseer/runs`.
#[derive(Deserialize, Default)]
pub struct OverseerRunsQuery {
    #[serde(default)]
    pub limit: Option<usize>,
}

/// `GET /api/sessions/:id/overseer/runs` — query overseer run history,
/// newest first, optionally capped by `limit`.
async fn list_overseer_runs(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(query): Query<OverseerRunsQuery>,
) -> Result<Json<Vec<OverseerRunRecord>>, ServerError> {
    let session_id = parse_session_id(&id)?;
    if state.db.get_session(&session_id)?.is_none() {
        return Err(ServerError::NotFoundSession(id));
    }
    let runs = state
        .db
        .list_overseer_runs(Some(&session_id), query.limit)?;
    Ok(Json(runs))
}

// ---------------------------------------------------------------------------
// Models & agents
// ---------------------------------------------------------------------------

/// `GET /api/models` — configured and discovered models.
async fn list_models(State(state): State<AppState>) -> Result<Json<Vec<ModelInfo>>, ServerError> {
    let mut models: Vec<ModelInfo> = state
        .models
        .iter()
        .map(|(id, model)| ModelInfo {
            id: id.clone(),
            provider: id
                .split_once('/')
                .map_or("", |(provider, _)| provider)
                .to_string(),
            name: model.name.clone().unwrap_or_else(|| id.clone()),
            status: "configured".to_string(),
            is_active: state.default_model.as_deref() == Some(id.as_str()),
        })
        .collect();
    models.extend(
        state
            .discovered_models
            .read()
            .expect("discovered model catalog lock poisoned")
            .iter()
            .filter(|(id, _)| !state.models.contains_key(*id))
            .map(|(id, model)| ModelInfo {
                id: id.clone(),
                provider: "opencode".to_string(),
                name: model.name.clone(),
                status: "discovered".to_string(),
                is_active: state.default_model.as_deref() == Some(id.as_str()),
            }),
    );
    models.sort_by(|left, right| left.id.cmp(&right.id));
    Ok(Json(models))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelRefreshResult {
    pub refreshed: bool,
    pub model_count: usize,
    pub warning: Option<String>,
}

/// `POST /api/models/refresh` — refresh OpenCode's zero-cost chat model list.
async fn refresh_models(
    State(state): State<AppState>,
) -> Result<Json<ModelRefreshResult>, ServerError> {
    match discover_opencode_free_models().await {
        Ok(models) if !models.is_empty() => {
            let discovered: BTreeMap<String, DiscoveredModel> = models
                .into_iter()
                .map(|model| (format!("opencode/{}", model.id), model))
                .collect();
            let count = discovered.len();
            *state
                .discovered_models
                .write()
                .expect("discovered model catalog lock poisoned") = discovered;
            Ok(Json(ModelRefreshResult {
                refreshed: true,
                model_count: count,
                warning: None,
            }))
        }
        Ok(_) => Ok(Json(ModelRefreshResult {
            refreshed: false,
            model_count: state
                .discovered_models
                .read()
                .expect("discovered model catalog lock poisoned")
                .len(),
            warning: Some(
                "OpenCode returned no eligible free chat models; keeping the last known catalog"
                    .to_string(),
            ),
        })),
        Err(error) => {
            tracing::warn!(%error, "could not refresh OpenCode model catalog; keeping last-known-good models");
            Ok(Json(ModelRefreshResult {
                refreshed: false,
                model_count: state
                    .discovered_models
                    .read()
                    .expect("discovered model catalog lock poisoned")
                    .len(),
                warning: Some(error.to_string()),
            }))
        }
    }
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct ConfiguredModel {
    pub name: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelInfo {
    pub id: String,
    pub provider: String,
    pub name: String,
    pub status: String,
    pub is_active: bool,
}

/// `GET /api/agents` — discovered agents.
///
/// This legacy global endpoint has no project/session context and therefore
/// cannot select a workspace-specific registry.
async fn list_agents(State(_state): State<AppState>) -> Result<Json<Vec<AgentInfo>>, ServerError> {
    Ok(Json(Vec::new()))
}

/// `GET /api/sessions/{id}/skills` — effective skill metadata for a session.
/// The workspace is resolved from the persisted session/project records.
async fn list_session_skills(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<Vec<mahcode_agent::SkillInfo>>, ServerError> {
    let session_id = parse_session_id(&id)?;
    let session = state
        .db
        .get_session(&session_id)?
        .ok_or_else(|| ServerError::NotFoundSession(id.clone()))?;
    let project = state
        .db
        .get_project_by_id(&session.project_id)?
        .ok_or_else(|| ServerError::NotFoundProject(session.project_id.clone()))?;
    let registry = SkillRegistry::discover(std::path::Path::new(&project.path));
    Ok(Json(registry.list()))
}

#[derive(Serialize)]
pub struct AgentInfo {
    pub name: String,
}

// ---------------------------------------------------------------------------
// Error mapping & helpers
// ---------------------------------------------------------------------------

impl IntoResponse for ServerError {
    fn into_response(self) -> Response {
        let (status, error) = match &self {
            ServerError::NotFoundSession(_) | ServerError::NotFoundProject(_) => {
                (StatusCode::NOT_FOUND, self.to_string())
            }
            ServerError::DuplicatePath(_) | ServerError::RunningSession(_) => {
                (StatusCode::CONFLICT, self.to_string())
            }
            ServerError::BadRequest(_) => (StatusCode::BAD_REQUEST, self.to_string()),
            ServerError::AlreadyRunning(_) => (StatusCode::CONFLICT, self.to_string()),
            _ => (StatusCode::INTERNAL_SERVER_ERROR, self.to_string()),
        };
        (status, Json(ApiError { error })).into_response()
    }
}

#[derive(Serialize)]
struct ApiError {
    error: String,
}

/// Parse a path segment into a [`SessionId`], yielding `400 Bad Request`
/// for anything that is not a valid UUID.
fn parse_session_id(id: &str) -> Result<SessionId, ServerError> {
    SessionId::from_str(id)
        .map_err(|_| ServerError::BadRequest(format!("invalid session id: {id}")))
}

// ---------------------------------------------------------------------------
// (no further sections)
// ---------------------------------------------------------------------------
