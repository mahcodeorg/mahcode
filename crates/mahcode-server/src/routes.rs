//! Axum REST API routes and the HTTP application router.
//!
//! [`build_router`] assembles an [`axum::Router`] from [`AppState`] and
//! registers every REST endpoint: health, projects, sessions, messages,
//! JSONL transcripts, session cancellation, and the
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
    extract::{Path, Query, State},
    http::StatusCode,
    middleware::from_fn_with_state,
    response::{IntoResponse, Json, Response},
    routing::{get, post},
};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::error::ServerError;

#[path = "routes_messages.rs"]
mod messages;
use crate::mcp::mcp_handler;
use crate::routes_web;
pub use crate::routes_web::{normalized_search_results, normalized_web_fetch_response};
use crate::web_provider::WebProvider;
use crate::ws::ws_handler;
use crate::antigravity_quota::QuotaSnapshot;
use crate::{
    Database, MessageRecord, ProjectRecord, SessionRecord, TranscriptEntry,
    TranscriptManager, assets::static_handler, permissions::PermissionCoordinator,
};
use mahcode_agent::{CancellationToken, ChildControlRegistry, SkillRegistry, SteerInput};
use mahcode_core::{EventBus, Session, SessionId, SessionStatus};
use mahcode_provider::{DiscoveredModel, LlmProvider};
use mahcode_tools::todo::TodoTool;
use messages::list_messages;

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
    /// In-process supervisors for live foreground and background child sessions.
    pub child_controls: ChildControlRegistry,
    /// In-memory todo tools shared by every turn in a session.
    pub todo_tools: Arc<RwLock<HashMap<SessionId, TodoTool>>>,
    /// Live user-input channels for running turns, used by the steer command.
    pub active_steers: Arc<RwLock<HashMap<SessionId, ActiveSteerSession>>>,
    /// Sessions currently executing a cross-engine migration.
    pub active_migrations: Arc<RwLock<HashMap<SessionId, crate::migration_state::ActiveMigration>>>,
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
    /// Relay client (remote access through `mahcode relay-server`).
    pub relay: crate::relay_client::RelayHandle,
    /// Antigravity quota cache (in-process, account-wide, 60s TTL).
    pub antigravity_quota: crate::antigravity_quota::AntigravityQuotaCache,
    /// OpenCode Go quota cache (in-process, account-wide, 120s TTL).
    pub opencode_quota: crate::opencode_quota::OpenCodeQuotaCache,
    /// Background processes started by agents (native and engine tasks).
    pub processes: crate::process_registry::ProcessRegistry,
    /// Interactive PTY terminals managed by the server.
    pub terminals: Arc<crate::terminals::TerminalRegistry>,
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
        if crate::dispatch_external::is_external_model_unavailable(id) {
            return false;
        }
        let base_id = strip_model_effort_suffix(id);
        if self.models.contains_key(id) || self.models.contains_key(base_id) {
            return true;
        }
        let discovered = self.discovered_models.read().expect("discovered model catalog lock poisoned");
        discovered.contains_key(id) || discovered.contains_key(base_id)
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
        let base_id = strip_model_effort_suffix(id);
        let guard = self
            .discovered_models
            .read()
            .expect("discovered model catalog lock poisoned");
        guard.get(id).cloned().or_else(|| guard.get(base_id).cloned())
    }

    /// Return context-window metadata only when the selected model catalog reports it.
    pub fn model_context_window(&self, id: &str) -> Option<usize> {
        let base_id = strip_model_effort_suffix(id);
        self.models
            .get(id)
            .or_else(|| self.models.get(base_id))
            .and_then(|model| model.context_window_tokens)
            .and_then(|tokens| usize::try_from(tokens).ok())
            .or_else(|| {
                self.discovered_model(id)
                    .or_else(|| self.discovered_model(base_id))
                    .and_then(|model| model.context_window_tokens)
                    .and_then(|tokens| usize::try_from(tokens).ok())
                    .or_else(|| {
                        static_context_window_for_model(id)
                            .or_else(|| static_context_window_for_model(base_id))
                            .and_then(|tokens| usize::try_from(tokens).ok())
                    })
            })
    }
}

/// Strip reasoning variant or effort suffix from a model identifier.
pub fn strip_model_effort_suffix(model_id: &str) -> &str {
    let trimmed = model_id.trim();
    if let Some((base, _)) = trimmed.split_once('#') {
        return base.trim();
    }
    if let Some((base, suffix)) = trimmed.rsplit_once(':')
        && mahcode_provider::model_registry::is_known_effort_suffix(suffix)
    {
        return base.trim();
    }
    for suffix in &["-high", "-low", "-medium", "-xhigh", "-max", "-none"] {
        if let Some(base) = trimmed.strip_suffix(suffix) {
            return base.trim();
        }
    }
    trimmed
}

fn static_context_window_for_model(id: &str) -> Option<u64> {
    let (provider, _) = id.split_once('/')?;
    match provider {
        "opencode-free" => mahcode_provider::context_window_for_model(id),
        _ => None,
    }
}
/// Live input channel and skill catalog for one running session.
#[derive(Clone)]
pub struct ActiveSteerSession {
    pub sender: tokio::sync::mpsc::UnboundedSender<SteerInput>,
    pub skills: SkillRegistry,
    /// Messages handed to the turn that it has not taken yet.
    pub waiting: mahcode_agent::WaitingSteers,
    /// Whether a new one can be forced from the start (the native runner), or
    /// only once the engine loop says so.
    pub forceable: bool,
}

// ---------------------------------------------------------------------------
// Router
// ---------------------------------------------------------------------------

/// Build the Axum HTTP application router from shared [`AppState`].
///
/// All REST endpoints live under `/api`; every other request falls back to
/// [`static_handler`], which serves embedded Web UI assets with SPA fallback
/// (or the built-in status page when no bundle is embedded). Unknown
/// `/api/*` paths keep returning `404 Not Found`. With `MAHCODE_WEB_UI=0`
/// (see [`crate::assets::WEB_UI_ENV`]) the daemon is API-only and every
/// non-API path answers `404`.
pub fn build_router(state: AppState) -> Router {
    build_router_with_cors(
        state,
        mahcode_core::secrets::get("MAHCODE_API_TOKEN"),
        false,
        crate::cors::AllowedOrigins::from_env(),
    )
}

pub(crate) fn build_unprotected_router(state: AppState, web_ui: bool) -> Router {
    let router = Router::new()
        .route("/api/health", get(health))
        .route(
            "/api/projects",
            get(crate::routes_project_patch::list_projects).post(create_project),
        )
        .route(
            "/api/projects/{id}",
            get(crate::routes_project_patch::get_project).delete(crate::routes_projects::delete_project),
        )
        .route("/api/sessions", get(list_sessions).post(create_session))
        .route(
            "/api/sessions/{id}",
            get(get_session)
                .patch(update_session)
                .delete(crate::routes_session_meta::delete_session),
        )
        .route("/api/sessions/{id}/messages", get(list_messages))
        .route(
            "/api/sessions/{id}/attachments",
            crate::routes_attachments::upload_route(),
        )
        .route(
            "/api/sessions/{id}/attachments/{name}",
            crate::routes_attachments::download_route(),
        )
        .route("/api/sessions/{id}/uploads", crate::routes_uploads::start_route())
        .route("/api/sessions/{id}/uploads/{upload_id}", crate::routes_uploads::piece_route())
        .route(
            "/api/sessions/{id}/image",
            crate::routes_image_preview::image_route(),
        )
        .route(
            "/api/v1/sessions",
            get(crate::routes_session_api::list_sessions)
                .post(crate::routes_session_api::create_session),
        )
        .route(
            "/api/v1/sessions/{id}",
            get(crate::routes_session_api::get_session)
                .delete(crate::routes_session_api::delete_session),
        )
        .route(
            "/api/v1/sessions/{id}/messages",
            post(crate::routes_session_api::send_message),
        )
        .route(
            "/api/v1/sessions/{id}/answer",
            post(crate::routes_session_api::answer_question),
        )
        .route(
            "/api/v1/sessions/{id}/wait",
            get(crate::routes_session_api::wait_for_session),
        )
        .route(
            "/api/v1/sessions/{id}/wait_idle",
            get(crate::routes_session_api::wait_for_session),
        )
        .route("/api/sessions/{id}/transcript", get(get_transcript))
        .route("/api/sessions/{id}/compaction/live", get(get_compaction_live))
        .route("/api/sessions/{id}/cancel", post(cancel_session))
        .route("/api/sessions/{id}/fork", post(crate::session_fork::fork_session))
        .route("/api/sessions/{id}/handoff", post(handoff_session_handler))
        .route("/api/sessions/{id}/handoff/stream", post(handoff_session_stream_handler))
        .route(
            "/api/utility-models",
            get(crate::routes_utility_models::get_utility_models)
                .put(crate::routes_utility_models::put_utility_models),
        )
        .route(
            "/api/handoff/model",
            get(crate::dispatch_handoff::get_handoff_model_handler)
                .put(crate::dispatch_handoff::set_handoff_model_handler),
        )
        .route("/api/sessions/{id}/skills", get(list_session_skills))
        .route("/api/sessions/{id}/mcp", get(crate::routes_mcp_status::list_session_mcp))
        .merge(crate::routes_modules::router())
        .route("/api/models", get(list_models))
        .route("/api/models/refresh", post(refresh_models))
        .route("/api/web/status", get(routes_web::web_status))
        .route("/api/web/search", post(routes_web::web_search))
        .route("/api/web/fetch", post(routes_web::web_fetch))
        .route("/api/web/crawl", post(routes_web::web_crawl))
        .route("/api/web/screenshot", post(routes_web::web_screenshot))
        .route("/api/antigravity/quota", get(get_antigravity_quota))
        .route("/api/claude/quota", get(get_claude_quota))
        .route("/api/codex/quota", get(get_codex_quota))
        .route("/api/opencode/quota", get(get_opencode_quota))
        .route("/api/agents", get(crate::routes_catalog::list_agents))
        .route("/api/skills", get(crate::routes_catalog::list_skills))
        .route("/api/ws", get(ws_handler))
        .route("/api/mcp", post(mcp_handler))
        // In front of every route above; see `privacy::gate`.
        .route_layer(axum::middleware::from_fn_with_state(state.clone(), crate::privacy::gate::gate))
        // Non-API requests (e.g. the Web UI's client-router paths such as
        // `/sessions/123`) are served by the static asset handler.
        ;
    if web_ui {
        router.fallback(static_handler).with_state(state)
    } else {
        router
            .fallback(crate::assets::api_only_handler)
            .with_state(state)
    }
}

/// Build the application router with bearer authentication for `/api/v1/*`.
/// When `protect_all_api` is true, legacy API endpoints are protected too.
#[cfg(test)]
pub(crate) fn build_router_with_api_security(
    state: AppState,
    token: Option<String>,
    protect_all_api: bool,
) -> Router {
    build_router_with_cors(state, token, protect_all_api, Default::default())
}

/// Build the application router with bearer authentication (as above) and
/// CORS access for the origins in `allowed_origins` (see [`crate::cors`]).
pub(crate) fn build_router_with_cors(
    state: AppState,
    token: Option<String>,
    protect_all_api: bool,
    allowed_origins: crate::cors::AllowedOrigins,
) -> Router {
    build_router_with_proxies(
        state,
        token,
        protect_all_api,
        allowed_origins,
        crate::client_ip::TrustedProxies::from_env(),
    )
}

/// [`build_router_with_cors`] with an explicit trusted-proxy set (see
/// [`crate::client_ip`]). Adds failed-auth throttling and the security
/// headers from [`crate::security_headers`] around every response.
pub(crate) fn build_router_with_proxies(
    state: AppState,
    token: Option<String>,
    protect_all_api: bool,
    allowed_origins: crate::cors::AllowedOrigins,
    trusted_proxies: crate::client_ip::TrustedProxies,
) -> Router {
    state
        .permission_service
        .set_attachments_root(state.transcript_mgr.all_attachments_dir());
    let trusted_proxies = std::sync::Arc::new(trusted_proxies);
    let relay = state.relay.clone();
    build_unprotected_router(state, crate::assets::web_ui_enabled())
        .layer(from_fn_with_state(
            crate::api_auth::ApiAuth::new(token, protect_all_api, allowed_origins)
                .with_trusted_proxies(std::sync::Arc::clone(&trusted_proxies))
                .with_relay(relay),
            crate::api_auth::require_bearer,
        ))
        .layer(from_fn_with_state(
            trusted_proxies,
            crate::security_headers::security_headers,
        ))
}

// Web endpoint handlers are implemented in `crate::routes_web`.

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

/// `GET /api/antigravity/quota` — Antigravity language-server quota snapshot.
async fn get_antigravity_quota(
    State(state): State<AppState>,
) -> Result<Json<QuotaSnapshot>, ServerError> {
    let snapshot = state.antigravity_quota.get().await;
    Ok(Json(snapshot))
}

/// `GET /api/claude/quota[?force=1]` — Claude subscription usage (5-hour / weekly limits).
async fn get_claude_quota(
    Query(params): Query<std::collections::HashMap<String, String>>,
) -> Result<Json<QuotaSnapshot>, ServerError> {
    let force = crate::claude_quota::parse_force_flag(params.get("force").map(String::as_str));
    Ok(Json(crate::claude_quota::ClaudeQuotaCache::shared().get_with_force(force).await))
}

/// `GET /api/codex/quota` — Codex (ChatGPT plan) 5-hour / weekly limits read
/// from the newest Codex rollout files.
async fn get_codex_quota() -> Result<Json<QuotaSnapshot>, ServerError> {
    Ok(Json(crate::codex_quota::CodexQuotaCache::shared().get().await))
}

/// `GET /api/opencode/quota?model=<id>` — OpenCode Go account-wide usage
/// windows plus the selected model's monthly cap group.
async fn get_opencode_quota(
    Query(params): Query<std::collections::HashMap<String, String>>,
    State(state): State<AppState>,
) -> Result<Json<QuotaSnapshot>, ServerError> {
    let model = params.get("model").map(String::as_str);
    let full_id = model.map(|m| crate::opencode_quota::normalize_model_id(m).1);
    let config = crate::opencode_quota::resolve_config(&state, full_id.as_deref());
    let snapshot = state.opencode_quota.get_with_model(&state.db, model, config).await;
    Ok(Json(snapshot))
}

// ---------------------------------------------------------------------------
// Projects
// ---------------------------------------------------------------------------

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
) -> Result<Json<Vec<crate::migration_state::SessionListEntry>>, ServerError> {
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
    let mut stats = state.db.session_message_stats()?;
    let checkpoints = state
        .db
        .latest_bot_checkpoints_by_session()
        .unwrap_or_default();
    Ok(Json(
        sessions
            .into_iter()
            .map(|session| {
                let mut stats = stats.remove(&session.id).unwrap_or_default();
                if let Some(cp) = checkpoints.get(&session.id) {
                    stats.context_tokens =
                        crate::bot_compactor::effective_context_tokens_for_checkpoint(
                            &state,
                            cp,
                            stats.context_tokens,
                        );
                }
                crate::migration_state::SessionListEntry::for_session(&state, session, stats)
            })
            .collect(),
    ))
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

    let validated_browser = match payload.browser.as_ref() {
        Some(pin) => Some(crate::browser_pin::validate_pin(pin).await?),
        None => None,
    };
    let mut session = Session::new(&payload.agent, &payload.project_id, parent_session_id);
    // Creating a session only allocates an empty conversation. No model turn
    // has started yet, so clients must not render it as actively thinking.
    session.status = SessionStatus::Idle;
    session.title = payload.title;
    state.db.insert_session(&session)?;
    if let Some(pin) = validated_browser.as_ref() {
        crate::browser_pin::apply_pin(session.id, pin);
    }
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
    #[serde(default)]
    pub browser: Option<crate::browser_pin::BrowserPinRequest>,
}

/// `GET /api/sessions/:id` — get a session by id.
async fn get_session(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<crate::migration_state::SessionWithMigration>, ServerError> {
    let session_id = parse_session_id(&id)?;
    let session = match state.db.get_session(&session_id)? {
        Some(session) => session,
        None => match crate::antigravity_history::read_antigravity_subagent_session(session_id) {
            Some(session) => session,
            None => return Err(ServerError::NotFoundSession(id)),
        },
    };
    Ok(Json(crate::migration_state::SessionWithMigration::for_session(&state, session)))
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
        state.db.update_session_title(&session_id, Some(title.clone()))?;
        session.title = Some(title.clone());
        let _ = state.event_bus.publish(mahcode_core::SystemEvent::SessionRenamed { session_id, title });
    }
    if let Some(selected_model) = payload.selected_model.as_deref() {
        crate::dispatch_external::check_external_model_available(selected_model)?;
        if !state.model_is_available(selected_model) {
            return Err(ServerError::BadRequest(format!("selected_model is not configured: {selected_model}")));
        }
        let old_model = session.selected_model.clone();
        let old_engine = session.last_engine.clone();
        state.db.update_session_selected_model(&session_id, Some(selected_model))?;
        session.selected_model = Some(selected_model.to_string());
        if crate::quota_block::is_different_quota_lane(
            old_model.as_deref(),
            old_engine.as_deref(),
            Some(selected_model),
        ) {
            crate::quota_block::handle_model_provider_switch(
                &state,
                session_id,
                old_model.as_deref(),
                old_engine.as_deref(),
                selected_model,
            );
            session.quota_blocked = None;
        }
        let _ = state.event_bus.publish(mahcode_core::SystemEvent::SessionModelChanged { session_id, selected_model: session.selected_model.clone() });
        let _ = state.event_bus.publish(crate::watchdog_runtime::compaction_settings_event(&state, session_id));
    }
    // After the model: a switch choice is filed under the engine of the model just chosen.
    crate::routes_migration::apply_migration_patch(&state, &mut session, payload.migration_strategy, payload.migration_summary_model.as_deref())?;
    crate::routes_session_meta::apply_session_flags(&state, &mut session, payload.pinned, payload.archived)?;
    crate::routes_permissions::apply_permission_patch(&state, &mut session, payload.permission_mode)?;
    crate::workspace_move::apply_workspace_move(&state, &mut session, payload.workspace_id.as_deref())?;
    Ok(Json(session))
}

#[derive(Deserialize, Serialize, Default)]
pub struct UpdateSessionRequest {
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub status: Option<SessionStatus>,
    #[serde(default)]
    pub selected_model: Option<String>,
    /// `true` pins (keeping an existing pin time), `false` unpins.
    #[serde(default)]
    pub pinned: Option<bool>,
    /// `true` archives (keeping an existing archive time), `false` unarchives.
    #[serde(default)]
    pub archived: Option<bool>,
    #[serde(default)]
    pub migration_strategy: Option<mahcode_core::MigrationStrategy>,
    #[serde(default)]
    pub migration_summary_model: Option<String>,
    #[serde(default, deserialize_with = "crate::routes_permissions::deserialize_permission_mode_patch")]
    pub permission_mode: Option<Option<crate::db_migrations_permissions::PermissionMode>>,
    #[serde(default)]
    pub workspace_id: Option<String>,
}

// ---------------------------------------------------------------------------
// Messages & transcripts
// ---------------------------------------------------------------------------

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

#[derive(Serialize)]
pub struct CompactionLiveResponse {
    pub live: Option<crate::compaction_live::CompactionLiveSnapshot>,
}

/// `GET /api/sessions/:id/compaction/live` — live or recently finished compaction state.
async fn get_compaction_live(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<CompactionLiveResponse>, ServerError> {
    let session_id = parse_session_id(&id)?;
    if state.db.get_session(&session_id)?.is_none() {
        return Err(ServerError::NotFoundSession(id));
    }
    Ok(Json(CompactionLiveResponse {
        live: crate::compaction_live::snapshot(&session_id),
    }))
}

// ---------------------------------------------------------------------------
// Session control
// ---------------------------------------------------------------------------

/// `POST /api/sessions/:id/cancel` — stop the session and its subagents and
/// discard queued turns (see [`crate::session_stop::stop_session`]).
async fn cancel_session(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<CancelResponse>, ServerError> {
    let session_id = parse_session_id(&id)?;
    if state.db.get_session(&session_id)?.is_none() {
        return Err(ServerError::NotFoundSession(id));
    }
    crate::session_stop::stop_session(&state, session_id).await?;
    Ok(Json(CancelResponse {
        cancelled: true,
        session_id: id,
    }))
}

#[derive(Serialize)]
pub struct CancelResponse {
    pub cancelled: bool,
    pub session_id: String,
}

/// `POST /api/sessions/:id/handoff` — summarize a session without triggering
/// external CLIs and create a new session in the same project.
async fn handoff_session_handler(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(payload): Json<crate::dispatch_handoff::HandoffRequest>,
) -> Result<Json<crate::dispatch_handoff::HandoffResponse>, ServerError> {
    let session_id = parse_session_id(&id)?;
    let response = crate::dispatch_handoff::handoff_session(
        &state,
        session_id,
        payload.model,
        payload.override_current,
        false,
    )
    .await?;
    Ok(Json(response))
}

/// `POST /api/sessions/:id/handoff/stream` — stream NDJSON handoff progress.
async fn handoff_session_stream_handler(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(payload): Json<crate::dispatch_handoff::HandoffRequest>,
) -> Result<axum::response::Response, ServerError> {
    let session_id = parse_session_id(&id)?;
    crate::dispatch_handoff::handoff_session_stream(
        state,
        session_id,
        payload.model,
        payload.override_current,
    )
    .await
}


// ---------------------------------------------------------------------------
// Models & agents
// ---------------------------------------------------------------------------

/// `GET /api/models` — configured and discovered models.
async fn list_models(State(state): State<AppState>) -> Result<Json<Vec<ModelInfo>>, ServerError> {
    let discovered_models = state
        .discovered_models
        .read()
        .expect("discovered model catalog lock poisoned")
        .clone();
    let mut models: Vec<ModelInfo> = state
        .models
        .iter()
        .filter(|(id, _)| !crate::dispatch_external::is_external_model_unavailable(id))
        .map(|(id, model)| {
            let meta = mahcode_provider::model_registry::lookup_model_metadata(id);
            let reasoning = meta.as_ref().is_some_and(|m| m.reasoning);
            let reasoning_efforts = meta
                .as_ref()
                .map_or_else(Vec::new, |m| m.reasoning_efforts.clone());
            ModelInfo {
                id: id.clone(),
                provider: id
                    .split_once('/')
                    .map_or("", |(provider, _)| provider)
                    .to_string(),
                name: model.name.clone().unwrap_or_else(|| id.clone()),
                status: "configured".to_string(),
                is_active: state.default_model.as_deref() == Some(id.as_str()),
                context_window_tokens: state
                    .model_context_window(id)
                    .and_then(|tokens| u64::try_from(tokens).ok()),
                reasoning,
                reasoning_efforts,
                vision: state.model_supports_images(id),
                secondary: false,
            }
        })
        .collect();
    models.extend(
        discovered_models
            .iter()
            .filter(|(id, _)| {
                !state.models.contains_key(*id)
                    && !crate::dispatch_external::is_external_model_unavailable(id)
            })
            .map(|(id, model)| {
                let meta = if !model.reasoning && model.reasoning_efforts.is_empty() {
                    mahcode_provider::model_registry::lookup_model_metadata(id)
                } else {
                    None
                };
                let reasoning = model.reasoning || meta.as_ref().is_some_and(|m| m.reasoning);
                let reasoning_efforts = if !model.reasoning_efforts.is_empty() {
                    model.reasoning_efforts.clone()
                } else {
                    meta.as_ref()
                        .map_or_else(Vec::new, |m| m.reasoning_efforts.clone())
                };
                ModelInfo {
                    id: id.clone(),
                    provider: id
                        .split_once('/')
                        .map_or("discovered", |(provider, _)| provider)
                        .to_string(),
                    name: model.name.clone(),
                    status: "discovered".to_string(),
                    is_active: state.default_model.as_deref() == Some(id.as_str()),
                    context_window_tokens: state
                        .model_context_window(id)
                        .and_then(|tokens| u64::try_from(tokens).ok()),
                    reasoning,
                    reasoning_efforts,
                    vision: state.model_supports_images(id),
                    secondary: false,
                }
            }),
    );

    crate::model_tiers::mark_secondary(&mut models);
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

/// `POST /api/models/refresh` — refresh discovered chat models (gateways plus local CLI engines).
async fn refresh_models(
    State(state): State<AppState>,
) -> Result<Json<ModelRefreshResult>, ServerError> {
    let discovered = crate::model_cache::run_discovery().await;
    let cache_path = crate::model_cache::model_catalog_cache_path();
    let count = crate::model_cache::replace_and_persist_discovered_models(
        &state.discovered_models,
        &cache_path,
        discovered,
    );
    Ok(Json(ModelRefreshResult {
        refreshed: true,
        model_count: count,
        warning: None,
    }))
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct ConfiguredModel {
    pub name: Option<String>,
    #[serde(default)]
    pub context_window_tokens: Option<u64>,
    /// Explicit image input override; `None` defers to catalog and heuristic.
    #[serde(default)]
    pub vision: Option<bool>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelInfo {
    pub id: String,
    pub provider: String,
    pub name: String,
    pub status: String,
    pub is_active: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub context_window_tokens: Option<u64>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub reasoning: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub reasoning_efforts: Vec<String>,
    pub vision: bool,
    /// Older/pinned version; UIs list it under "More models".
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub secondary: bool,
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
    let workspace = crate::routes_git::resolve_session_workspace(&project, &session);
    let registry = SkillRegistry::discover(&workspace);
    Ok(Json(registry.list()))
}

// ---------------------------------------------------------------------------
// Error mapping & helpers
// ---------------------------------------------------------------------------

impl IntoResponse for ServerError {
    fn into_response(self) -> Response {
        // A code of its own, so clients can offer the way to the setting.
        if let ServerError::UtilityModelNeeded(section) = &self {
            let body = serde_json::json!({ "error": "utility_model_needed", "section": section, "message": self.to_string() });
            return (StatusCode::BAD_REQUEST, Json(body)).into_response();
        }
        if let Some(code) = match self {
            ServerError::GitNotInstalled => Some("git_not_installed"),
            ServerError::NotAGitRepo => Some("not_a_git_repo"),
            _ => None,
        } {
            let body = serde_json::json!({ "error": code, "code": code, "message": self.to_string() });
            return (StatusCode::PRECONDITION_FAILED, Json(body)).into_response();
        }
        let (status, error) = match &self {
            ServerError::NotFoundSession(_) | ServerError::NotFoundProject(_) => {
                (StatusCode::NOT_FOUND, self.to_string())
            }
            ServerError::DuplicatePath(_)
            | ServerError::RunningSession(_)
            | ServerError::SessionBusy(_)
            | ServerError::SessionLocked(_)
            | ServerError::PendingQuestion(_)
            | ServerError::IdempotencyConflict(_)
            | ServerError::ChildSessionViewOnly(_) => (StatusCode::CONFLICT, self.to_string()),
            ServerError::SessionStartFailed(_) => {
                (StatusCode::SERVICE_UNAVAILABLE, self.to_string())
            }
            ServerError::BadRequest(_) | ServerError::UtilityModel(_) => {
                (StatusCode::BAD_REQUEST, self.to_string())
            }
            ServerError::UnsupportedPermissionMode => (StatusCode::UNPROCESSABLE_ENTITY, self.to_string()),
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
pub(crate) fn parse_session_id(id: &str) -> Result<SessionId, ServerError> {
    SessionId::from_str(id)
        .map_err(|_| ServerError::BadRequest(format!("invalid session id: {id}")))
}

// ---------------------------------------------------------------------------
// (no further sections)
// ---------------------------------------------------------------------------
