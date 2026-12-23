//! `/api/usage` HTTP routes (E9 Q1).
//!
//! Aggregates per-provider quota caches into [`UsageOverview`] / [`ProviderUsage`]
//! and enforces a 30-second per-provider cooldown on forced refreshes.

use std::collections::HashMap;
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use axum::extract::{Extension, Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Json, Response};
use axum::routing::{get, post};
use axum::Router;
use serde_json::json;

use crate::AppState;
use crate::antigravity_quota::{BoxFuture, QuotaSnapshot};
use crate::usage_map::{is_configured, provider_usage};
use crate::usage_overview::{ProviderUsage, UsageOverview, UsageProviderId};

const REFRESH_COOLDOWN: Duration = Duration::from_secs(30);

/// Snapshot + configuration/plan metadata returned by a [`UsageSnapshotSource`].
#[derive(Clone, Debug)]
pub(crate) struct ProviderSnapshot {
    pub snapshot: QuotaSnapshot,
    pub configured: bool,
    pub plan: Option<String>,
}

/// Abstraction over the four quota caches so route tests can mock snapshots
/// without hitting the network or filesystem.
pub(crate) trait UsageSnapshotSource: Send + Sync {
    fn fetch<'a>(
        &'a self,
        state: &'a AppState,
        provider: UsageProviderId,
        force: bool,
    ) -> BoxFuture<'a, ProviderSnapshot>;
}

/// Live snapshot source backed by the four in-process quota caches.
pub(crate) struct RealUsageSnapshotSource;

impl UsageSnapshotSource for RealUsageSnapshotSource {
    fn fetch<'a>(
        &'a self,
        state: &'a AppState,
        provider: UsageProviderId,
        force: bool,
    ) -> BoxFuture<'a, ProviderSnapshot> {
        Box::pin(async move {
            match provider {
                UsageProviderId::Claude => {
                    let snapshot = crate::claude_quota::ClaudeQuotaCache::shared()
                        .get_with_force(force)
                        .await;
                    let configured = is_configured(UsageProviderId::Claude, &snapshot);
                    ProviderSnapshot {
                        snapshot,
                        configured,
                        plan: None,
                    }
                }
                UsageProviderId::Codex => {
                    let (snapshot, plan) = crate::codex_quota::CodexQuotaCache::shared()
                        .get_with_plan_force(force)
                        .await;
                    let configured = is_configured(UsageProviderId::Codex, &snapshot);
                    ProviderSnapshot {
                        snapshot,
                        configured,
                        plan,
                    }
                }
                UsageProviderId::Antigravity => {
                    let snapshot = state.antigravity_quota.get_with_force(force).await;
                    let configured = is_configured(UsageProviderId::Antigravity, &snapshot);
                    ProviderSnapshot {
                        snapshot,
                        configured,
                        plan: None,
                    }
                }
                UsageProviderId::OpenCodeGo => {
                    let config = crate::opencode_quota::resolve_config(state, None);
                    let configured = config.is_some();
                    let plan = config.as_ref().map(|c| c.plan.clone());
                    let snapshot = state
                        .opencode_quota
                        .get_with_model_force(&state.db, None, config, force)
                        .await;
                    ProviderSnapshot {
                        snapshot,
                        configured,
                        plan,
                    }
                }
            }
        })
    }
}

/// Per-provider cooldown limiter allowing at most one forced refresh per 30 s.
pub(crate) struct UsageRefreshLimiter {
    last_refresh: tokio::sync::Mutex<HashMap<UsageProviderId, Instant>>,
    clock: Arc<dyn Fn() -> Instant + Send + Sync>,
}

impl UsageRefreshLimiter {
    pub(crate) fn new() -> Self {
        Self::with_clock(Arc::new(Instant::now))
    }

    pub(crate) fn with_clock(clock: Arc<dyn Fn() -> Instant + Send + Sync>) -> Self {
        Self {
            last_refresh: tokio::sync::Mutex::new(HashMap::new()),
            clock,
        }
    }

    pub(crate) fn shared() -> &'static Arc<Self> {
        static SHARED: OnceLock<Arc<UsageRefreshLimiter>> = OnceLock::new();
        SHARED.get_or_init(|| Arc::new(Self::new()))
    }

    /// Returns `true` when a forced refresh is allowed for `provider` (and records
    /// the attempt), or `false` when still within the 30-second cooldown window.
    pub(crate) async fn try_acquire(&self, provider: UsageProviderId) -> bool {
        let mut guard = self.last_refresh.lock().await;
        let now = (self.clock)();
        if let Some(prev) = guard.get(&provider)
            && now.saturating_duration_since(*prev) < REFRESH_COOLDOWN
        {
            return false;
        }
        guard.insert(provider, now);
        true
    }
}

#[derive(Clone)]
struct UsageDeps {
    source: Arc<dyn UsageSnapshotSource>,
    limiter: Arc<UsageRefreshLimiter>,
}

enum UsageRouteError {
    UnknownProvider(String),
}

impl IntoResponse for UsageRouteError {
    fn into_response(self) -> Response {
        match self {
            Self::UnknownProvider(raw) => (
                StatusCode::NOT_FOUND,
                Json(json!({
                    "error": "unknown_provider",
                    "message": format!("unknown usage provider: {raw}"),
                })),
            )
                .into_response(),
        }
    }
}

fn parse_provider_id(raw: &str) -> Result<UsageProviderId, UsageRouteError> {
    match raw {
        "claude" => Ok(UsageProviderId::Claude),
        "codex" => Ok(UsageProviderId::Codex),
        "antigravity" => Ok(UsageProviderId::Antigravity),
        "opencode-go" => Ok(UsageProviderId::OpenCodeGo),
        _ => Err(UsageRouteError::UnknownProvider(raw.to_string())),
    }
}

async fn fetch_provider(
    state: &AppState,
    deps: &UsageDeps,
    id: UsageProviderId,
    force: bool,
) -> ProviderUsage {
    let raw = deps.source.fetch(state, id, force).await;
    provider_usage(id, &raw.snapshot, raw.configured, raw.plan)
}

async fn refresh_one(
    state: &AppState,
    deps: &UsageDeps,
    id: UsageProviderId,
) -> ProviderUsage {
    let force = deps.limiter.try_acquire(id).await;
    fetch_provider(state, deps, id, force).await
}

async fn get_usage(
    State(state): State<AppState>,
    Extension(deps): Extension<UsageDeps>,
) -> Json<UsageOverview> {
    let (claude, codex, antigravity, opencode) = tokio::join!(
        fetch_provider(&state, &deps, UsageProviderId::Claude, false),
        fetch_provider(&state, &deps, UsageProviderId::Codex, false),
        fetch_provider(&state, &deps, UsageProviderId::Antigravity, false),
        fetch_provider(&state, &deps, UsageProviderId::OpenCodeGo, false),
    );
    Json(UsageOverview {
        providers: vec![claude, codex, antigravity, opencode],
    })
}

async fn refresh_provider(
    State(state): State<AppState>,
    Extension(deps): Extension<UsageDeps>,
    Path(raw): Path<String>,
) -> Result<Json<ProviderUsage>, UsageRouteError> {
    let id = parse_provider_id(&raw)?;
    Ok(Json(refresh_one(&state, &deps, id).await))
}

async fn refresh_all(
    State(state): State<AppState>,
    Extension(deps): Extension<UsageDeps>,
) -> Json<UsageOverview> {
    let (claude, codex, antigravity, opencode) = tokio::join!(
        refresh_one(&state, &deps, UsageProviderId::Claude),
        refresh_one(&state, &deps, UsageProviderId::Codex),
        refresh_one(&state, &deps, UsageProviderId::Antigravity),
        refresh_one(&state, &deps, UsageProviderId::OpenCodeGo),
    );
    Json(UsageOverview {
        providers: vec![claude, codex, antigravity, opencode],
    })
}

/// Build `/api/usage` routes with custom snapshot source and limiter (for tests).
pub(crate) fn usage_routes_with(
    source: Arc<dyn UsageSnapshotSource>,
    limiter: Arc<UsageRefreshLimiter>,
) -> Router<AppState> {
    let deps = UsageDeps { source, limiter };
    Router::new()
        .route("/api/usage", get(get_usage))
        .route("/api/usage/refresh", post(refresh_all))
        .route("/api/usage/{provider}/refresh", post(refresh_provider))
        .layer(Extension(deps))
}

/// Routes for `/api/usage` and `/api/usage/**/refresh`.
pub(crate) fn usage_routes() -> Router<AppState> {
    usage_routes_with(
        Arc::new(RealUsageSnapshotSource),
        Arc::clone(UsageRefreshLimiter::shared()),
    )
}

#[cfg(test)]
#[path = "routes_usage_tests.rs"]
mod tests;
