//! `/api/usage` HTTP routes (E9 Q1).
//!
//! Aggregates per-provider quota caches into [`UsageOverview`] / [`ProviderUsage`]
//! and enforces a 30-second per-provider cooldown on forced refreshes.

use std::collections::HashMap;
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use axum::extract::{Extension, Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Json, Response};
use axum::routing::{get, post};
use axum::Router;
use chrono::{DateTime, TimeDelta, Utc};
use mahcode_core::SystemEvent;
use serde::Deserialize;
use serde_json::json;

use crate::AppState;
use crate::antigravity_quota::{BoxFuture, QuotaSnapshot};
use crate::db_usage::maybe_prune_usage_samples;
use crate::usage_map::{is_configured, provider_usage};
use crate::usage_overview::{
    ProviderUsage, UsageHistory, UsageOverview, UsageProviderId, UsageStatus,
};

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

const POLL_INTERVAL: Duration = Duration::from_secs(60);
const DEFAULT_HISTORY_DAYS: i64 = 7;

enum UsageRouteError {
    UnknownProvider(String),
    InvalidSince(String),
    Internal(String),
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
            Self::InvalidSince(raw) => (
                StatusCode::BAD_REQUEST,
                Json(json!({
                    "error": "invalid_since",
                    "message": format!("invalid RFC3339 since timestamp: {raw}"),
                })),
            )
                .into_response(),
            Self::Internal(msg) => (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({
                    "error": "internal",
                    "message": msg,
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

fn record_and_prune(state: &AppState, usage: &ProviderUsage) {
    let now = Utc::now();
    let _ = state.db.record_usage_samples(usage, now);
    maybe_prune_usage_samples(&state.db, now);
}

fn emit_usage_updated(state: &AppState, id: UsageProviderId) {
    let _ = state.event_bus.publish(SystemEvent::UsageUpdated {
        provider: id.as_str().to_string(),
    });
}

async fn fetch_provider(
    state: &AppState,
    deps: &UsageDeps,
    id: UsageProviderId,
    force: bool,
) -> ProviderUsage {
    let raw = deps.source.fetch(state, id, force).await;
    let usage = provider_usage(id, &raw.snapshot, raw.configured, raw.plan);
    record_and_prune(state, &usage);
    usage
}

async fn refresh_one(
    state: &AppState,
    deps: &UsageDeps,
    id: UsageProviderId,
) -> ProviderUsage {
    let force = deps.limiter.try_acquire(id).await;
    let usage = fetch_provider(state, deps, id, force).await;
    emit_usage_updated(state, id);
    usage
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

#[derive(Deserialize)]
struct HistoryQuery {
    provider: String,
    window: String,
    #[serde(default)]
    since: Option<String>,
}

async fn get_history(
    State(state): State<AppState>,
    Query(query): Query<HistoryQuery>,
) -> Result<Json<UsageHistory>, UsageRouteError> {
    let id = parse_provider_id(&query.provider)?;
    let since = match query.since.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        Some(raw) => DateTime::parse_from_rfc3339(raw)
            .map(|dt| dt.with_timezone(&Utc))
            .map_err(|_| UsageRouteError::InvalidSince(raw.to_string()))?,
        None => Utc::now() - TimeDelta::days(DEFAULT_HISTORY_DAYS),
    };
    let points = state
        .db
        .usage_history(id, &query.window, since, None)
        .map_err(|e| UsageRouteError::Internal(e.to_string()))?;
    Ok(Json(UsageHistory { points }))
}

/// Snapshot of a provider's state used for change detection by the poller.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ProviderFingerprint {
    pub status: UsageStatus,
    pub headline_used: Option<f64>,
}

pub(crate) fn fingerprint_of(usage: &ProviderUsage) -> ProviderFingerprint {
    let headline_used = usage.headline.as_ref().and_then(|h| {
        usage
            .groups
            .iter()
            .find(|g| g.label == h.group)
            .and_then(|g| g.windows.iter().find(|w| w.id == h.window_id))
            .map(|w| w.used_fraction)
    });
    ProviderFingerprint {
        status: usage.status,
        headline_used,
    }
}

fn headline_changed(a: Option<f64>, b: Option<f64>) -> bool {
    match (a, b) {
        (None, None) => false,
        (Some(x), Some(y)) => (x - y).abs() >= 1e-6,
        _ => true,
    }
}

/// Pure change-detection helper: returns providers whose status or headline
/// `used_fraction` changed compared to `prev`.
pub(crate) fn detect_changed_providers(
    prev: &HashMap<UsageProviderId, ProviderFingerprint>,
    current: &[ProviderUsage],
) -> Vec<UsageProviderId> {
    current
        .iter()
        .filter_map(|usage| {
            let next_fp = fingerprint_of(usage);
            let changed = match prev.get(&usage.id) {
                None => true,
                Some(old_fp) => {
                    old_fp.status != next_fp.status
                        || headline_changed(old_fp.headline_used, next_fp.headline_used)
                }
            };
            changed.then_some(usage.id)
        })
        .collect()
}

/// Background poller that samples usage every 60 s and broadcasts
/// `usage_updated` when a provider's status or headline `used_fraction` changes.
pub fn spawn_usage_poller(state: AppState) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        if cfg!(test) {
            return;
        }
        let deps = UsageDeps {
            source: Arc::new(RealUsageSnapshotSource),
            limiter: Arc::clone(UsageRefreshLimiter::shared()),
        };
        let mut prev: HashMap<UsageProviderId, ProviderFingerprint> = HashMap::new();
        let mut interval = tokio::time::interval(POLL_INTERVAL);
        interval.tick().await;
        loop {
            interval.tick().await;
            let (claude, codex, antigravity, opencode) = tokio::join!(
                fetch_provider(&state, &deps, UsageProviderId::Claude, false),
                fetch_provider(&state, &deps, UsageProviderId::Codex, false),
                fetch_provider(&state, &deps, UsageProviderId::Antigravity, false),
                fetch_provider(&state, &deps, UsageProviderId::OpenCodeGo, false),
            );
            let current = [claude, codex, antigravity, opencode];
            for id in detect_changed_providers(&prev, &current) {
                emit_usage_updated(&state, id);
            }
            for usage in &current {
                prev.insert(usage.id, fingerprint_of(usage));
            }
        }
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
        .route("/api/usage/history", get(get_history))
        .route("/api/usage/refresh", post(refresh_all))
        .route("/api/usage/{provider}/refresh", post(refresh_provider))
        .layer(Extension(deps))
}

/// Routes for `/api/usage`, `/api/usage/history`, and `/api/usage/**/refresh`.
pub(crate) fn usage_routes() -> Router<AppState> {
    usage_routes_with(
        Arc::new(RealUsageSnapshotSource),
        Arc::clone(UsageRefreshLimiter::shared()),
    )
}

#[cfg(test)]
#[path = "routes_usage_tests.rs"]
mod tests;
#[cfg(test)]
#[path = "routes_usage_history_tests.rs"]
mod history_tests;
