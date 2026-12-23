//! OpenCode Go quota meter backend.
//!
//! Polls the OpenCode Go usage endpoint (`GET https://opencode.ai/zen/go/v1/usage`)
//! with the OpenCode Go API key from `[providers.opencode-go]`, and the per-model
//! monthly cap from `GET .../v1/models` (each model's `go.monthly_usage.go`).
//! Combines the account-wide windows with per-model metered spend from the
//! local `provider_charges` ledger, and renders everything on the
//! [`AntigravityQuotaSnapshot`] shape so `QuotaSection` needs no new UI.
//!
//! Cache: 120 s TTL, stale-while-error fallback, exponential backoff after
//! failures (30 s → doubles → 15 min cap), last-good snapshot persisted to
//! `<data>/opencode_quota_cache.json`.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use chrono::{DateTime, Utc};
use reqwest::Client;
use serde::Deserialize;

use crate::antigravity_quota::{
    BoxFuture, Clock, QuotaBucket, QuotaGroup, QuotaSnapshot, QuotaSummary, RealClock,
};

/// How long a successful usage fetch is considered fresh.
const QUOTA_TTL: Duration = Duration::from_secs(120);
/// First backoff after a failed fetch; doubles per consecutive failure.
const FAILED_RETRY: Duration = Duration::from_secs(30);
/// Upper bound for the failure backoff.
const MAX_BACKOFF: Duration = Duration::from_secs(15 * 60);
/// File holding the last good snapshot across restarts.
const CACHE_FILE: &str = "opencode_quota_cache.json";

/// Default OpenCode Go endpoint when the provider has no configured base URL.
pub(crate) const DEFAULT_BASE_URL: &str = "https://opencode.ai/zen/go/v1";
/// Plan tier used for per-model caps. `[providers.opencode-go]` has no plan key
/// plumbed into the daemon yet, so callers pass this default.
pub(crate) const DEFAULT_PLAN: &str = "go";
/// Provider prefix of OpenCode Go model ids.
const PROVIDER: &str = "opencode-go";

/// Everything the live fetcher needs, resolved from the daemon's provider config.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct OpenCodeGoConfig {
    pub base_url: String,
    pub api_key: String,
    pub plan: String,
}

impl OpenCodeGoConfig {
    /// `{base}/usage` (base without trailing slash).
    pub(crate) fn usage_url(&self) -> String {
        format!("{}/usage", self.base_url.trim_end_matches('/'))
    }

    /// `{base}/models` (base without trailing slash).
    pub(crate) fn models_url(&self) -> String {
        format!("{}/models", self.base_url.trim_end_matches('/'))
    }
}

/// Resolve the OpenCode Go base URL + key from the same discovered-model
/// catalog `resolve_provider_for_model` uses (preferring `full_id`'s entry).
pub(crate) fn resolve_config(state: &crate::routes::AppState, full_id: Option<&str>) -> Option<OpenCodeGoConfig> {
    let model = full_id.and_then(|id| state.discovered_model(id)).or_else(|| {
        let guard = state.discovered_models.read().expect("discovered model catalog lock poisoned");
        guard
            .values()
            .find(|m| m.id.starts_with("opencode-go/") && m.api_key.is_some())
            .cloned()
    })?;
    let api_key = model.api_key?;
    let base_url = if model.base_url.trim().is_empty() { DEFAULT_BASE_URL.to_string() } else { model.base_url };
    Some(OpenCodeGoConfig { base_url, api_key, plan: DEFAULT_PLAN.to_string() })
}

/// Normalise a requested model id into `(bare, full)`, e.g.
/// `opencode-go/glm-5.3-flash#high` -> (`glm-5.3-flash`, `opencode-go/glm-5.3-flash`).
pub(crate) fn normalize_model_id(id: &str) -> (String, String) {
    let base = crate::routes::strip_model_effort_suffix(id.trim());
    let bare = base.strip_prefix("opencode-go/").unwrap_or(base);
    (bare.to_string(), format!("{PROVIDER}/{bare}"))
}

// ---------------------------------------------------------------------------
// Wire shapes
// ---------------------------------------------------------------------------

/// OpenCode Go usage envelope.
#[derive(Clone, Debug, Deserialize)]
pub(crate) struct UsageEnvelope {
    pub usage: OpenCodeUsage,
}

/// The three account-wide usage windows.
#[derive(Clone, Debug, Deserialize)]
pub(crate) struct OpenCodeUsage {
    pub rolling: QuotaWindow,
    pub weekly: QuotaWindow,
    pub monthly: QuotaWindow,
}

/// One usage window.
#[derive(Clone, Debug, Deserialize)]
pub(crate) struct QuotaWindow {
    pub percent: u8,
    #[serde(rename = "resetsAt")]
    pub resets_at: String,
}

/// Model catalog envelope.
#[derive(Clone, Debug, Deserialize)]
pub(crate) struct ModelsEnvelope {
    #[serde(default)]
    pub data: Vec<ModelEntry>,
}

/// One model entry with its per-plan monthly dollar cap.
#[derive(Clone, Debug, Deserialize)]
pub(crate) struct ModelEntry {
    pub id: String,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub go: Option<ModelGoPlan>,
}

/// `go` plan monthly dollar cap for one model.
#[derive(Clone, Debug, Deserialize)]
pub(crate) struct ModelGoPlan {
    /// Per-plan monthly dollar cap, keyed by plan (`go`, `go-plus`, `go-teams`).
    /// `null` for models without a per-model cap.
    #[serde(default)]
    pub monthly_usage: Option<HashMap<String, f64>>,
}

/// A failed usage fetch; `retry_after` comes from the server when it says.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct FetchFailure {
    pub message: String,
    pub retry_after: Option<Duration>,
}

impl From<String> for FetchFailure {
    fn from(message: String) -> Self {
        Self { message, retry_after: None }
    }
}

impl From<&str> for FetchFailure {
    fn from(message: &str) -> Self {
        message.to_string().into()
    }
}

// ---------------------------------------------------------------------------
// Fetch seam (unit-testable via [`OpenCodeQuotaSource`])
// ---------------------------------------------------------------------------

/// Source of OpenCode Go usage data and per-model caps. Implementations are
/// mocked in tests; [`RealSource`] hits the network.
pub(crate) type FetchResult<'a> = BoxFuture<'a, Result<(OpenCodeUsage, Vec<ModelEntry>), FetchFailure>>;
pub(crate) trait OpenCodeQuotaSource: Send + Sync {
    fn fetch(&self, config: OpenCodeGoConfig) -> FetchResult<'_>;
}

/// Fetches usage + caps from the network with the given config.
struct RealSource;

impl OpenCodeQuotaSource for RealSource {
    fn fetch(&self, config: OpenCodeGoConfig) -> FetchResult<'_> {
        Box::pin(fetch_usage_and_caps(config))
    }
}

/// Perform the live fetch: call `/usage` and `/models` with the bearer key.
async fn fetch_usage_and_caps(config: OpenCodeGoConfig) -> Result<(OpenCodeUsage, Vec<ModelEntry>), FetchFailure> {
    let api_key = config.api_key.clone();
    let client = Client::builder()
        .timeout(Duration::from_secs(10))
        .build()
        .map_err(|e| format!("client error: {e}"))?;
    let usage_url = config.usage_url();
    let models_url = config.models_url();
    let usage_response = client
        .get(usage_url)
        .bearer_auth(&api_key)
        .header("User-Agent", format!("mahcode/{}", env!("CARGO_PKG_VERSION")))
        .send()
        .await
        .map_err(|e| format!("transport error: {}", e.without_url()))?;
    let status = usage_response.status();
    if !status.is_success() {
        let retry_after = usage_response
            .headers()
            .get(reqwest::header::RETRY_AFTER)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.trim().parse::<u64>().ok())
            .map(Duration::from_secs);
        let message = if status.as_u16() == 429 {
            "OpenCode Go usage endpoint is rate limiting (HTTP 429)".to_string()
        } else {
            format!("usage endpoint returned HTTP {}", status.as_u16())
        };
        return Err(FetchFailure { message, retry_after });
    }
    let usage: UsageEnvelope = usage_response.json().await.map_err(|e| {
        format!("unreadable usage response: {}", e.without_url())
    })?;
    // Per-model caps are optional: a failing or unreadable `/models` must not
    // hide the account-wide usage windows.
    let models = fetch_models(&client, &models_url, &api_key).await;
    Ok((usage.usage, models))
}

/// Fetch the per-model cap catalog; any failure yields an empty list.
async fn fetch_models(client: &Client, url: &str, api_key: &str) -> Vec<ModelEntry> {
    let response = match client.get(url).bearer_auth(api_key).send().await {
        Ok(response) if response.status().is_success() => response,
        Ok(response) => {
            tracing::warn!(status = response.status().as_u16(), "OpenCode Go models endpoint failed");
            return Vec::new();
        }
        Err(error) => {
            tracing::warn!(error = %error.without_url(), "OpenCode Go models request failed");
            return Vec::new();
        }
    };
    match response.json::<ModelsEnvelope>().await {
        Ok(models) => models.data,
        Err(error) => {
            tracing::warn!(error = %error.without_url(), "unreadable OpenCode Go models response");
            Vec::new()
        }
    }
}

// ---------------------------------------------------------------------------
// Pure helpers (unit-tested)
// ---------------------------------------------------------------------------

/// Start of the current monthly window = monthly `resets_at` minus one
/// calendar month.
pub(crate) fn monthly_window_start(resets_at: &str) -> Option<DateTime<Utc>> {
    let end = DateTime::parse_from_rfc3339(resets_at).ok()?;
    let start = end
        .checked_sub_months(chrono::Months::new(1))
        .map(|dt| dt.with_timezone(&Utc))?;
    Some(start)
}

/// Format a dollar amount (nano-dollars) as `$X.XX`.
pub(crate) fn format_dollars(cost_nanos: u64) -> String {
    let dollars = cost_nanos as f64 / 1e9;
    format!("${dollars:.2}")
}

/// Bucket for one OpenCode Go window.
fn window_bucket(window: &str, label: &str, w: &QuotaWindow) -> QuotaBucket {
    QuotaBucket {
        bucket_id: window.to_string(),
        display_name: label.to_string(),
        description: None,
        window: window.to_string(),
        remaining_fraction: (1.0 - (w.percent as f64) / 100.0).clamp(0.0, 1.0),
        reset_time: Some(w.resets_at.clone()),
        multiplier: None,
    }
}

/// Map account-wide usage into the shared snapshot groups: "OpenCode Go" with
/// Rolling / Weekly / Monthly buckets.
pub(crate) fn usage_to_groups(usage: &OpenCodeUsage) -> Vec<QuotaGroup> {
    vec![QuotaGroup {
        display_name: "OpenCode Go".to_string(),
        description: None,
        buckets: vec![
            window_bucket("rolling", "Rolling (5h)", &usage.rolling),
            window_bucket("weekly", "Weekly", &usage.weekly),
            window_bucket("monthly", "Monthly", &usage.monthly),
        ],
    }]
}

/// Bucket for one model's monthly cap: used fraction = spend / cap.
pub(crate) fn model_cap_bucket(
    spend_nanos: u64,
    cap_nanos: u64,
) -> QuotaBucket {
    let used = if cap_nanos > 0 {
        (spend_nanos as f64 / cap_nanos as f64).clamp(0.0, 1.0)
    } else {
        0.0
    };
    QuotaBucket {
        bucket_id: "monthly-model-cap".to_string(),
        display_name: "Monthly model cap".to_string(),
        description: Some(format!(
            "{} of {} this month",
            format_dollars(spend_nanos),
            format_dollars(cap_nanos),
        )),
        window: "monthly".to_string(),
        remaining_fraction: (1.0 - used).clamp(0.0, 1.0),
        reset_time: None,
        multiplier: None,
    }
}

/// Monthly dollar cap for `plan` (falling back to [`DEFAULT_PLAN`]).
pub(crate) fn plan_cap_dollars(entry: &ModelEntry, plan: &str) -> Option<f64> {
    let caps = entry.go.as_ref()?.monthly_usage.as_ref()?;
    caps.get(plan).or_else(|| caps.get(DEFAULT_PLAN)).copied()
}

// ---------------------------------------------------------------------------
// Cache
// ---------------------------------------------------------------------------


#[derive(Default)]
struct CacheInner {
    last_good: Option<(QuotaSummary, DateTime<Utc>)>,
    last_error: Option<String>,
    next_attempt: Option<DateTime<Utc>>,
    consecutive_failures: u32,
    models: Vec<ModelEntry>,
    /// Monthly window `resetsAt` from the last successful usage fetch.
    monthly_resets_at: Option<String>,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct PersistedSnapshot {
    summary: QuotaSummary,
    fetched_at: DateTime<Utc>,
    #[serde(default)]
    monthly_resets_at: Option<String>,
}

fn backoff_for(failures: u32, retry_after: Option<Duration>) -> Duration {
    let exp = FAILED_RETRY.saturating_mul(1u32 << failures.saturating_sub(1).min(5));
    exp.min(MAX_BACKOFF).max(retry_after.unwrap_or_default().min(MAX_BACKOFF))
}

/// Account-wide OpenCode Go usage cache: 2 min TTL, stale-while-error
/// fallback, exponential backoff after failures, last good value persisted
/// to disk.
#[derive(Clone)]
pub struct OpenCodeQuotaCache {
    inner: Arc<tokio::sync::Mutex<CacheInner>>,
    clock: Arc<dyn Clock>,
    source: Arc<dyn OpenCodeQuotaSource>,
    persist_path: Option<PathBuf>,
}

impl OpenCodeQuotaCache {
    pub fn new() -> Self {
        let mut cache = Self::with_parts(RealClock, RealSource);
        let path = crate::daemon::default_data_dir().join(CACHE_FILE);
        cache.load_persisted(&path);
        cache.persist_path = Some(path);
        cache
    }

    pub(crate) fn load_persisted(&mut self, path: &std::path::Path) {
        let Ok(text) = std::fs::read_to_string(path) else { return };
        let Ok(saved) = serde_json::from_str::<PersistedSnapshot>(&text) else { return };
        if let Ok(mut inner) = self.inner.try_lock() {
            inner.last_good = Some((saved.summary, saved.fetched_at));
            inner.monthly_resets_at = saved.monthly_resets_at;
        }
    }

    pub(crate) fn with_parts(
        clock: impl Clock + 'static,
        source: impl OpenCodeQuotaSource + 'static,
    ) -> Self {
        Self {
            inner: Arc::new(tokio::sync::Mutex::new(CacheInner::default())),
            clock: Arc::new(clock),
            source: Arc::new(source),
            persist_path: None,
        }
    }

    /// Return the in-memory cached snapshot without triggering any fetch or
    /// blocking on an in-flight refresh.
    pub(crate) fn peek_cached(&self) -> Option<QuotaSnapshot> {
        let inner = self.inner.try_lock().ok()?;
        let (summary, at) = inner.last_good.as_ref()?;
        Some(QuotaSnapshot::from_summary(summary.clone(), *at, false))
    }

    /// Return the current quota snapshot, refreshing when stale or empty.
    /// `model` may be full (`opencode-go/x#high`) or bare (`x`); `config` is
    /// the resolved provider config (`None` when OpenCode Go is not set up).
    pub(crate) async fn get_with_model(
        &self,
        db: &crate::db::Database,
        model: Option<&str>,
        config: Option<OpenCodeGoConfig>,
    ) -> QuotaSnapshot {
        self.get_with_model_force(db, model, config, false).await
    }

    /// Return the current quota snapshot. When `force` is `true`, bypasses the
    /// 120s fresh TTL and active failure backoff while keeping mutex serialization.
    pub(crate) async fn get_with_model_force(
        &self,
        db: &crate::db::Database,
        model: Option<&str>,
        config: Option<OpenCodeGoConfig>,
        force: bool,
    ) -> QuotaSnapshot {
        let mut inner = self.inner.lock().await;
        let now = self.clock.now();
        let plan = config.as_ref().map_or(DEFAULT_PLAN, |c| c.plan.as_str()).to_string();
        let fresh = !force && inner.last_good.as_ref().is_some_and(|(_, at)| now < *at + QUOTA_TTL);
        let backing_off = !force && inner.next_attempt.is_some_and(|next| now < next);
        let Some(config) = config.filter(|_| !fresh && !backing_off) else {
            return match &inner.last_good {
                Some((summary, at)) => {
                    let summary = self.with_model_cap(summary.clone(), &inner, db, model, &plan, now);
                    QuotaSnapshot::from_summary(summary, *at, !fresh)
                }
                None if fresh || backing_off => {
                    QuotaSnapshot::unavailable_with_error(inner.last_error.clone().unwrap_or_default())
                }
                None => QuotaSnapshot::unavailable_with_error("no OpenCode Go provider configured".to_string()),
            };
        };
        match self.source.fetch(config).await {
            Ok((usage, models)) => {
                let summary = QuotaSummary { groups: usage_to_groups(&usage), description: None, notes: Vec::new() };
                inner.last_good = Some((summary.clone(), now));
                inner.last_error = None;
                inner.next_attempt = None;
                inner.consecutive_failures = 0;
                inner.models = models;
                inner.monthly_resets_at = Some(usage.monthly.resets_at.clone());
                self.persist(&summary, now, inner.monthly_resets_at.clone());
                let summary = self.with_model_cap(summary, &inner, db, model, &plan, now);
                QuotaSnapshot::from_summary(summary, now, false)
            }
            Err(err) => {
                inner.consecutive_failures += 1;
                let wait = backoff_for(inner.consecutive_failures, err.retry_after);
                inner.next_attempt = Some(now + wait);
                inner.last_error = Some(err.message.clone());
                match &inner.last_good {
                    Some((summary, at)) => {
                        let summary = self.with_model_cap(summary.clone(), &inner, db, model, &plan, now);
                        QuotaSnapshot::from_summary(summary, *at, true)
                    }
                    None => QuotaSnapshot::unavailable_with_error(err.message),
                }
            }
        }
    }

    /// Add the selected model's monthly-cap group onto the summary.
    fn with_model_cap(
        &self,
        mut summary: QuotaSummary,
        inner: &CacheInner,
        db: &crate::db::Database,
        model: Option<&str>,
        plan: &str,
        now: DateTime<Utc>,
    ) -> QuotaSummary {
        let Some(model) = model else { return summary };
        let (bare, full) = normalize_model_id(model);
        let Some(entry) = inner.models.iter().find(|m| m.id == bare) else { return summary };
        let Some(cap_dollars) = plan_cap_dollars(entry, plan) else { return summary };
        let since = inner
            .monthly_resets_at
            .as_deref()
            .and_then(monthly_window_start)
            .unwrap_or(now - chrono::Duration::days(30));
        let spend_nanos = db.sum_charges(PROVIDER, &full, since.timestamp_micros()).unwrap_or(0).max(0) as u64;
        summary.groups.push(QuotaGroup {
            display_name: entry.name.clone().unwrap_or(bare),
            description: None,
            buckets: vec![model_cap_bucket(spend_nanos, (cap_dollars * 1e9) as u64)],
        });
        summary
    }

    fn persist(&self, summary: &QuotaSummary, fetched_at: DateTime<Utc>, monthly_resets_at: Option<String>) {
        let Some(path) = &self.persist_path else { return };
        let saved = PersistedSnapshot { summary: summary.clone(), fetched_at, monthly_resets_at };
        if let Ok(text) = serde_json::to_string(&saved) {
            let _ = std::fs::write(path, text);
        }
    }
}

impl Default for OpenCodeQuotaCache {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
#[path = "opencode_quota_tests.rs"]
mod opencode_quota_tests;
