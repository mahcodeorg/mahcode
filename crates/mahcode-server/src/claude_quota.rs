//! Claude (subscription) quota meter backend.
//!
//! Reads the Claude Code OAuth access token that the `claude` CLI stores
//! locally (macOS Keychain item `Claude Code-credentials`, or
//! `$CLAUDE_CONFIG_DIR/.credentials.json` / `~/.claude/.credentials.json`),
//! then calls `GET https://api.anthropic.com/api/oauth/usage`. The response's
//! `limits` array is mapped onto the same [`QuotaSummary`] shape as the
//! Antigravity meter so the frontend renders both with one component.
//!
//! The token is never logged, persisted, or refreshed here: refreshing would
//! rotate the refresh token underneath the `claude` CLI. An expired token is
//! reported as unavailable until the CLI refreshes it on its next run.

use std::path::PathBuf;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use chrono::{DateTime, Utc};
use reqwest::Client;
use serde::Deserialize;

use crate::antigravity_quota::{
    BoxFuture, Clock, QuotaBucket, QuotaGroup, QuotaNote, QuotaSnapshot, QuotaSummary, RealClock,
};
use crate::external_stream::RateLimitWindow;

/// How long a successful usage fetch is considered fresh.
const QUOTA_TTL: Duration = Duration::from_secs(120);
/// Cadence for the gentle background re-probe task.
pub(crate) const PROBE_INTERVAL: Duration = Duration::from_secs(10 * 60);
/// Re-probe when an exhausted bucket's reset is in the past or within this window.
const RESET_APPROACH_SECS: i64 = 60;
/// First backoff after a failed fetch; doubles per consecutive failure.
const FAILED_RETRY: Duration = Duration::from_secs(30);
/// Upper bound for the failure backoff (the usage endpoint rate-limits with
/// HTTP 429; hammering it on every client poll keeps the limit tripped).
const MAX_BACKOFF: Duration = Duration::from_secs(15 * 60);
/// File (in the daemon data dir) holding the last good snapshot so a daemon
/// restart shows cached usage instead of hiding the meter.
const CACHE_FILE: &str = "claude_quota_cache.json";
const USAGE_URL: &str = "https://api.anthropic.com/api/oauth/usage";
const OAUTH_BETA: &str = "oauth-2025-04-20";
const KEYCHAIN_SERVICE: &str = "Claude Code-credentials";

// ---------------------------------------------------------------------------
// Credentials
// ---------------------------------------------------------------------------

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CredentialsFile {
    claude_ai_oauth: Option<OAuthCreds>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct OAuthCreds {
    access_token: String,
    /// Epoch milliseconds.
    #[serde(default)]
    expires_at: Option<i64>,
    #[serde(default)]
    subscription_type: Option<String>,
}

/// Extract the `subscriptionType` field from the Claude Code credentials JSON
/// when present (e.g. `"max"`, `"pro"`).
pub(crate) fn plan_from_credentials(json: &str) -> Option<String> {
    let file: CredentialsFile = serde_json::from_str(json).ok()?;
    file.claude_ai_oauth?
        .subscription_type
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

/// Parse the credentials JSON blob and return a non-expired access token.
pub(crate) fn token_from_credentials(json: &str, now: DateTime<Utc>) -> Result<String, String> {
    let file: CredentialsFile =
        serde_json::from_str(json).map_err(|_| "unreadable Claude credentials".to_string())?;
    let creds = file
        .claude_ai_oauth
        .ok_or_else(|| "Claude Code is not signed in with a subscription".to_string())?;
    if creds.expires_at.is_some_and(|ms| ms <= now.timestamp_millis()) {
        return Err("Claude OAuth token expired; run `claude` to refresh".to_string());
    }
    if creds.access_token.is_empty() {
        return Err("Claude OAuth token missing".to_string());
    }
    Ok(creds.access_token)
}

fn credentials_path() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os("CLAUDE_CONFIG_DIR") {
        return Some(PathBuf::from(dir).join(".credentials.json"));
    }
    std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".claude/.credentials.json"))
}

/// Message returned when the CLI's own login is unusable but a long-lived
/// `claude setup-token` token is configured. Must never say "expired" or tell
/// the user to run `claude`.
pub(crate) const LIVE_ONLY_MESSAGE: &str = "Live usage updates while Claude Code is running";

/// Choose an access token from the CLI credentials JSON, or return an error
/// describing why the usage endpoint cannot be queried.
///
/// When `has_long_lived_token` is true, an unusable (missing, expired, empty,
/// or unreadable) CLI login returns [`LIVE_ONLY_MESSAGE`] instead of asking the
/// user to refresh or sign in with `claude`.
pub(crate) fn resolve_credentials_token(
    json: Option<&str>,
    has_long_lived_token: bool,
    now: DateTime<Utc>,
) -> Result<String, String> {
    let err = match json {
        Some(text) => match token_from_credentials(text, now) {
            Ok(token) => return Ok(token),
            Err(err) => err,
        },
        None => "no Claude Code credentials found".to_string(),
    };
    if has_long_lived_token {
        return Err(LIVE_ONLY_MESSAGE.to_string());
    }
    Err(err)
}

/// Load the raw credentials JSON: Keychain on macOS first, then the file.
async fn load_credentials_json() -> Option<String> {
    if cfg!(target_os = "macos") {
        let out = tokio::process::Command::new("security")
            .args(["find-generic-password", "-s", KEYCHAIN_SERVICE, "-w"])
            .output()
            .await
            .ok();
        if let Some(out) = out.filter(|o| o.status.success()) {
            let text = String::from_utf8_lossy(&out.stdout).trim().to_string();
            if !text.is_empty() {
                return Some(text);
            }
        }
    }
    tokio::fs::read_to_string(credentials_path()?).await.ok()
}

// ---------------------------------------------------------------------------
// Usage response → QuotaSummary
// ---------------------------------------------------------------------------

#[derive(Deserialize)]
pub(crate) struct UsageResponse {
    #[serde(default)]
    limits: Vec<UsageLimit>,
    #[serde(default)]
    extra_usage: Option<ExtraUsage>,
    #[serde(flatten)]
    #[allow(dead_code)]
    extra: serde_json::Map<String, serde_json::Value>,
}

#[derive(Deserialize)]
struct ExtraUsage {
    #[serde(default)]
    is_enabled: Option<bool>,
    #[serde(default)]
    monthly_limit: Option<f64>,
    #[serde(default)]
    used_credits: Option<f64>,
    #[serde(default)]
    utilization: Option<f64>,
    #[serde(default)]
    resets_at: Option<String>,
    #[serde(flatten)]
    #[allow(dead_code)]
    extra: serde_json::Map<String, serde_json::Value>,
}

#[derive(Deserialize)]
struct UsageLimit {
    kind: String,
    #[serde(default)]
    group: Option<String>,
    #[serde(default)]
    percent: f64,
    #[serde(default)]
    resets_at: Option<String>,
    #[serde(default)]
    scope: Option<serde_json::Value>,
    #[serde(default)]
    multiplier: Option<serde_json::Value>,
    #[serde(flatten)]
    #[allow(dead_code)]
    extra: serde_json::Map<String, serde_json::Value>,
}

fn format_multiplier(value: &serde_json::Value) -> Option<String> {
    match value {
        serde_json::Value::String(s) => {
            let trimmed = s.trim();
            if trimmed.is_empty() { None } else { Some(trimmed.to_string()) }
        }
        serde_json::Value::Number(n) => {
            let v = n.as_f64()?;
            if !v.is_finite() || v <= 0.0 || (v - 1.0).abs() < f64::EPSILON {
                return None;
            }
            if (v.fract()).abs() < f64::EPSILON {
                Some(format!("{}x", v as i64))
            } else {
                Some(format!("{v:.1}x"))
            }
        }
        _ => None,
    }
}

fn extra_usage_note(extra: &ExtraUsage) -> Option<QuotaNote> {
    if extra.is_enabled != Some(true) {
        return None;
    }
    let detail = if let Some(util) = extra.utilization {
        Some(format!("{}% used", util.round() as i64))
    } else if let (Some(used), Some(limit)) = (extra.used_credits, extra.monthly_limit) {
        Some(format!("{used:.2} / {limit:.2} credits"))
    } else {
        None
    };
    Some(QuotaNote {
        label: "Extra usage enabled".to_string(),
        detail,
        expires_at: extra.resets_at.clone(),
        url: None,
    })
}

impl UsageLimit {
    fn window(&self) -> &'static str {
        match self.group.as_deref() {
            Some("session") => "5h",
            _ if self.kind == "session" => "5h",
            _ => "weekly",
        }
    }

    fn scope_model(&self) -> Option<String> {
        let model = self.scope.as_ref()?.get("model")?;
        model
            .get("display_name")
            .or_else(|| model.get("id"))
            .and_then(|v| v.as_str())
            .map(str::to_string)
    }

    fn bucket(&self) -> QuotaBucket {
        let window = self.window();
        let label = if window == "5h" { "5-hour session limit" } else { "Weekly limit" };
        QuotaBucket {
            bucket_id: self.kind.clone(),
            display_name: label.to_string(),
            description: None,
            window: window.to_string(),
            remaining_fraction: (1.0 - self.percent / 100.0).clamp(0.0, 1.0),
            reset_time: self.resets_at.clone(),
            multiplier: self.multiplier.as_ref().and_then(format_multiplier),
        }
    }
}

/// Map `limits` into groups: unscoped limits under "All models", each
/// model-scoped limit under "<Model> only". Groups keep API order.
pub(crate) fn summary_from_usage(usage: UsageResponse) -> QuotaSummary {
    let mut groups: Vec<QuotaGroup> = Vec::new();
    for limit in &usage.limits {
        let name = match limit.scope_model() {
            Some(model) => format!("{model} only"),
            None => "All models".to_string(),
        };
        let bucket = limit.bucket();
        match groups.iter_mut().find(|g| g.display_name == name) {
            Some(group) => group.buckets.push(bucket),
            None => groups.push(QuotaGroup { display_name: name, description: None, buckets: vec![bucket] }),
        }
    }
    let notes = usage.extra_usage.as_ref().and_then(extra_usage_note).into_iter().collect();
    QuotaSummary { groups, description: None, notes }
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

async fn fetch_usage(token: &str) -> Result<QuotaSummary, FetchFailure> {
    let client = Client::builder()
        .timeout(Duration::from_secs(10))
        .build()
        .map_err(|e| format!("client error: {e}"))?;
    let response = client
        .get(USAGE_URL)
        .bearer_auth(token)
        .header("anthropic-beta", OAUTH_BETA)
        .send()
        .await
        .map_err(|e| format!("transport error: {}", e.without_url()))?;
    let status = response.status();
    if !status.is_success() {
        let retry_after = response
            .headers()
            .get(reqwest::header::RETRY_AFTER)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.trim().parse::<u64>().ok())
            .map(Duration::from_secs);
        let message = if status.as_u16() == 429 {
            "Claude usage endpoint is rate limiting (HTTP 429)".to_string()
        } else {
            format!("usage endpoint returned HTTP {}", status.as_u16())
        };
        return Err(FetchFailure { message, retry_after });
    }
    let usage: UsageResponse = response
        .json()
        .await
        .map_err(|e| format!("unreadable usage response: {}", e.without_url()))?;
    Ok(summary_from_usage(usage))
}

// ---------------------------------------------------------------------------
// Source + cache
// ---------------------------------------------------------------------------

pub(crate) trait ClaudeUsageSource: Send + Sync {
    fn fetch(&self, now: DateTime<Utc>) -> BoxFuture<'_, Result<QuotaSummary, FetchFailure>>;
}

struct RealSource;

impl ClaudeUsageSource for RealSource {
    fn fetch(&self, now: DateTime<Utc>) -> BoxFuture<'_, Result<QuotaSummary, FetchFailure>> {
        Box::pin(async move {
            let json = load_credentials_json().await;
            let plan = json.as_deref().and_then(plan_from_credentials);
            let token = if let Ok(token) = resolve_credentials_token(json.as_deref(), false, now) {
                token
            } else {
                let has_long_lived = crate::claude_auth::oauth_token().await.is_some();
                resolve_credentials_token(json.as_deref(), has_long_lived, now)?
            };
            let mut summary = fetch_usage(&token).await?;
            summary.description = plan;
            Ok(summary)
        })
    }
}

#[derive(Default)]
struct CacheInner {
    last_good: Option<(QuotaSummary, DateTime<Utc>)>,
    last_error: Option<String>,
    /// No fetch before this instant (failure backoff), with or without data.
    next_attempt: Option<DateTime<Utc>>,
    consecutive_failures: u32,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct PersistedSnapshot {
    summary: QuotaSummary,
    fetched_at: DateTime<Utc>,
}

/// Account-wide Claude usage cache: 2 min TTL, stale-while-error fallback,
/// exponential backoff after failures, last good value persisted to disk.
#[derive(Clone)]
pub struct ClaudeQuotaCache {
    inner: Arc<tokio::sync::Mutex<CacheInner>>,
    clock: Arc<dyn Clock>,
    source: Arc<dyn ClaudeUsageSource>,
    persist_path: Option<PathBuf>,
}

fn backoff_for(failures: u32, retry_after: Option<Duration>) -> Duration {
    let exp = FAILED_RETRY.saturating_mul(1u32 << failures.saturating_sub(1).min(5));
    exp.min(MAX_BACKOFF).max(retry_after.unwrap_or_default().min(MAX_BACKOFF))
}

/// Pure eligibility check for the gentle 10-minute background re-probe.
/// Never probes during active failure backoff (`Retry-After` / 429).
pub(crate) fn should_background_probe(
    last_good: Option<(&QuotaSummary, DateTime<Utc>)>,
    next_attempt: Option<DateTime<Utc>>,
    now: DateTime<Utc>,
) -> bool {
    if next_attempt.is_some_and(|next| now < next) {
        return false;
    }
    let Some((summary, fetched_at)) = last_good else {
        return true;
    };
    if now >= fetched_at + PROBE_INTERVAL {
        return true;
    }
    let approach = chrono::TimeDelta::seconds(RESET_APPROACH_SECS);
    summary.groups.iter().flat_map(|g| g.buckets.iter()).any(|b| {
        if b.remaining_fraction > 0.0 {
            return false;
        }
        b.reset_time
            .as_deref()
            .and_then(|raw| DateTime::parse_from_rfc3339(raw).ok())
            .is_some_and(|reset| reset.with_timezone(&Utc) <= now + approach)
    })
}

impl ClaudeQuotaCache {
    pub fn new() -> Self {
        let mut cache = Self::with_parts(RealClock, RealSource);
        let path = crate::daemon::default_data_dir().join(CACHE_FILE);
        cache.load_persisted(&path);
        cache.persist_path = Some(path);
        cache
    }

    /// Seed the cache from a previously persisted snapshot (served as stale
    /// until a live fetch succeeds).
    pub(crate) fn load_persisted(&mut self, path: &std::path::Path) {
        let Ok(text) = std::fs::read_to_string(path) else { return };
        let Ok(saved) = serde_json::from_str::<PersistedSnapshot>(&text) else { return };
        if let Ok(mut inner) = self.inner.try_lock() {
            inner.last_good = Some((saved.summary, saved.fetched_at));
        }
    }

    /// Process-wide shared instance used by the HTTP route.
    pub fn shared() -> &'static Self {
        static SHARED: OnceLock<ClaudeQuotaCache> = OnceLock::new();
        SHARED.get_or_init(Self::new)
    }

    pub(crate) fn with_parts(
        clock: impl Clock + 'static,
        source: impl ClaudeUsageSource + 'static,
    ) -> Self {
        Self {
            inner: Arc::new(tokio::sync::Mutex::new(CacheInner::default())),
            clock: Arc::new(clock),
            source: Arc::new(source),
            persist_path: None,
        }
    }

    pub async fn get(&self) -> QuotaSnapshot {
        self.get_with_plan_force(false).await.0
    }

    /// Return the in-memory cached snapshot without triggering any fetch or
    /// blocking on an in-flight refresh.
    pub(crate) fn peek_cached(&self) -> Option<(QuotaSnapshot, Option<String>)> {
        let inner = self.inner.try_lock().ok()?;
        let (summary, at) = inner.last_good.as_ref()?;
        let snapshot = QuotaSnapshot::from_summary(summary.clone(), *at, false);
        Some((snapshot, summary.description.clone()))
    }

    /// Return the current quota snapshot. When `force` is true, bypasses the
    /// 120s fresh TTL while still respecting active `Retry-After` / backoff.
    pub async fn get_with_force(&self, force: bool) -> QuotaSnapshot {
        self.get_with_plan_force(force).await.0
    }

    /// Return the current quota snapshot and optional subscription tier
    /// (`subscriptionType` from the credentials JSON, if present).
    pub async fn get_with_plan_force(&self, force: bool) -> (QuotaSnapshot, Option<String>) {
        let mut inner = self.inner.lock().await;
        let now = self.clock.now();
        if !force
            && let Some((summary, at)) = &inner.last_good
            && now < *at + QUOTA_TTL
        {
            return (QuotaSnapshot::from_summary(summary.clone(), *at, false), summary.description.clone());
        }
        // Backing off after a failure: serve what we have without refetching.
        if let Some(next) = inner.next_attempt
            && now < next
        {
            return match &inner.last_good {
                Some((summary, at)) => (
                    QuotaSnapshot::from_summary_with_error(summary.clone(), *at, true, inner.last_error.clone()),
                    summary.description.clone(),
                ),
                None => (QuotaSnapshot::unavailable_with_error(inner.last_error.clone().unwrap_or_default()), None),
            };
        }
        match self.source.fetch(now).await {
            Ok(summary) => {
                let plan = summary.description.clone();
                inner.last_good = Some((summary.clone(), now));
                inner.last_error = None;
                inner.next_attempt = None;
                inner.consecutive_failures = 0;
                self.persist(&summary, now);
                (QuotaSnapshot::from_summary(summary, now, false), plan)
            }
            Err(err) => {
                inner.consecutive_failures += 1;
                let wait = backoff_for(inner.consecutive_failures, err.retry_after);
                inner.next_attempt = Some(now + wait);
                inner.last_error = Some(err.message.clone());
                match &inner.last_good {
                    Some((summary, at)) => (
                        QuotaSnapshot::from_summary_with_error(summary.clone(), *at, true, Some(err.message)),
                        summary.description.clone(),
                    ),
                    None => (QuotaSnapshot::unavailable_with_error(err.message), None),
                }
            }
        }
    }

    /// Run a gentle background re-probe if eligible. Returns `true` if a live
    /// fetch was attempted.
    pub(crate) async fn probe_if_due(&self) -> bool {
        let mut inner = self.inner.lock().await;
        let now = self.clock.now();
        let last_good = inner.last_good.as_ref().map(|(s, at)| (s, *at));
        if !should_background_probe(last_good, inner.next_attempt, now) {
            return false;
        }
        match self.source.fetch(now).await {
            Ok(summary) => {
                inner.last_good = Some((summary.clone(), now));
                inner.last_error = None;
                inner.next_attempt = None;
                inner.consecutive_failures = 0;
                self.persist(&summary, now);
            }
            Err(err) => {
                inner.consecutive_failures += 1;
                let wait = backoff_for(inner.consecutive_failures, err.retry_after);
                inner.next_attempt = Some(now + wait);
                inner.last_error = Some(err.message);
            }
        }
        true
    }
}

impl ClaudeQuotaCache {
    fn persist(&self, summary: &QuotaSummary, fetched_at: DateTime<Utc>) {
        let Some(path) = &self.persist_path else { return };
        let saved = PersistedSnapshot { summary: summary.clone(), fetched_at };
        if let Ok(text) = serde_json::to_string(&saved) {
            let _ = std::fs::write(path, text);
        }
    }
}

/// Map a live stream window onto the usage-API bucket it mirrors.
fn live_bucket_meta(name: &str) -> Option<(&'static str, &'static str, &'static str)> {
    match name {
        "five_hour" => Some(("session", "5h", "5-hour session limit")),
        "seven_day" => Some(("weekly_all", "weekly", "Weekly limit")),
        _ => None,
    }
}

/// Merge live windows into `base` (the last HTTP snapshot, if any): matching
/// buckets are updated in place, missing ones added under "All models", and
/// buckets the stream does not report are kept.
pub(crate) fn merge_live_windows(base: Option<QuotaSummary>, windows: &[RateLimitWindow]) -> QuotaSummary {
    let mut summary = base.unwrap_or(QuotaSummary { groups: Vec::new(), description: None, notes: Vec::new() });
    for w in windows {
        let Some((id, window, label)) = live_bucket_meta(&w.name) else { continue };
        let remaining = (1.0 - w.utilization).clamp(0.0, 1.0);
        let reset = w
            .resets_at
            .and_then(|secs| DateTime::<Utc>::from_timestamp(secs, 0))
            .map(|t| t.to_rfc3339());
        let existing = summary.groups.iter_mut().flat_map(|g| g.buckets.iter_mut()).find(|b| b.bucket_id == id);
        if let Some(bucket) = existing {
            bucket.remaining_fraction = remaining;
            if reset.is_some() {
                bucket.reset_time = reset;
            }
            continue;
        }
        let bucket = QuotaBucket {
            bucket_id: id.to_string(),
            display_name: label.to_string(),
            description: None,
            window: window.to_string(),
            remaining_fraction: remaining,
            reset_time: reset,
            multiplier: None,
        };
        match summary.groups.iter_mut().find(|g| g.display_name == "All models") {
            Some(group) => group.buckets.push(bucket),
            None => summary.groups.insert(
                0,
                QuotaGroup { display_name: "All models".to_string(), description: None, buckets: vec![bucket] },
            ),
        }
    }
    summary
}

impl ClaudeQuotaCache {
    /// Record live usage from a Claude Code `rate_limit_event` as the latest
    /// good snapshot: fresh for the normal TTL, persisted, failures cleared.
    pub(crate) async fn record_live_windows(&self, windows: &[RateLimitWindow]) {
        if !windows.iter().any(|w| live_bucket_meta(&w.name).is_some()) {
            return;
        }
        let mut inner = self.inner.lock().await;
        let now = self.clock.now();
        let base = inner.last_good.take().map(|(summary, _)| summary);
        let summary = merge_live_windows(base, windows);
        inner.last_good = Some((summary.clone(), now));
        inner.last_error = None;
        inner.next_attempt = None;
        inner.consecutive_failures = 0;
        self.persist(&summary, now);
    }
}

/// Feed live windows into the process-wide cache (no-op in unit tests, which
/// must not touch the real data dir, and outside a tokio runtime).
pub(crate) fn record_live_windows_shared(windows: Vec<RateLimitWindow>) {
    if cfg!(test) || windows.is_empty() {
        return;
    }
    if let Ok(handle) = tokio::runtime::Handle::try_current() {
        handle.spawn(async move { ClaudeQuotaCache::shared().record_live_windows(&windows).await });
    }
}

/// Parse an optional `?force=...` query parameter (`1`, `true`, `yes`).
pub(crate) fn parse_force_flag(raw: Option<&str>) -> bool {
    raw.is_some_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "true" | "yes"))
}

/// Spawn the gentle 10-minute background re-probe task; abort on shutdown.
/// Skips silently when Claude credentials are missing or expired, and is a
/// no-op under `cfg!(test)`.
pub fn spawn_background_probe() -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        if cfg!(test) {
            return;
        }
        let mut interval = tokio::time::interval(PROBE_INTERVAL);
        // First tick fires immediately; wait one full interval before probing.
        interval.tick().await;
        loop {
            interval.tick().await;
            let Some(json) = load_credentials_json().await else {
                continue;
            };
            if token_from_credentials(&json, Utc::now()).is_err() {
                continue;
            }
            ClaudeQuotaCache::shared().probe_if_due().await;
        }
    })
}

impl Default for ClaudeQuotaCache {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
#[path = "claude_quota_tests.rs"]
mod claude_quota_tests;
