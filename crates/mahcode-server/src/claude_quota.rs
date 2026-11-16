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
    BoxFuture, Clock, QuotaBucket, QuotaGroup, QuotaSnapshot, QuotaSummary, RealClock,
};

/// How long a successful usage fetch is considered fresh.
const QUOTA_TTL: Duration = Duration::from_secs(60);
/// Minimum spacing between failed attempts when nothing is cached.
const FAILED_RETRY: Duration = Duration::from_secs(30);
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
    QuotaSummary { groups, description: None }
}

async fn fetch_usage(token: &str) -> Result<QuotaSummary, String> {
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
        return Err(format!("usage endpoint returned HTTP {}", status.as_u16()));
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
    fn fetch(&self, now: DateTime<Utc>) -> BoxFuture<'_, Result<QuotaSummary, String>>;
}

struct RealSource;

impl ClaudeUsageSource for RealSource {
    fn fetch(&self, now: DateTime<Utc>) -> BoxFuture<'_, Result<QuotaSummary, String>> {
        Box::pin(async move {
            let json = load_credentials_json()
                .await
                .ok_or_else(|| "no Claude Code credentials found".to_string())?;
            let token = token_from_credentials(&json, now)?;
            fetch_usage(&token).await
        })
    }
}

#[derive(Default)]
struct CacheInner {
    last_good: Option<(QuotaSummary, DateTime<Utc>)>,
    last_error: Option<String>,
    last_attempt: Option<DateTime<Utc>>,
}

/// Account-wide Claude usage cache: 60s TTL, stale-while-error fallback.
#[derive(Clone)]
pub struct ClaudeQuotaCache {
    inner: Arc<tokio::sync::Mutex<CacheInner>>,
    clock: Arc<dyn Clock>,
    source: Arc<dyn ClaudeUsageSource>,
}

impl ClaudeQuotaCache {
    pub fn new() -> Self {
        Self::with_parts(RealClock, RealSource)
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
        }
    }

    pub async fn get(&self) -> QuotaSnapshot {
        let mut inner = self.inner.lock().await;
        let now = self.clock.now();
        if let Some((summary, at)) = &inner.last_good
            && now < *at + QUOTA_TTL
        {
            return QuotaSnapshot::from_summary(summary.clone(), *at, false);
        }
        if inner.last_good.is_none()
            && let Some(last) = inner.last_attempt
            && now < last + FAILED_RETRY
        {
            return QuotaSnapshot::unavailable_with_error(inner.last_error.clone().unwrap_or_default());
        }
        inner.last_attempt = Some(now);
        match self.source.fetch(now).await {
            Ok(summary) => {
                inner.last_good = Some((summary.clone(), now));
                inner.last_error = None;
                QuotaSnapshot::from_summary(summary, now, false)
            }
            Err(err) => {
                inner.last_error = Some(err.clone());
                match &inner.last_good {
                    Some((summary, at)) => QuotaSnapshot::from_summary(summary.clone(), *at, true),
                    None => QuotaSnapshot::unavailable_with_error(err),
                }
            }
        }
    }
}

impl Default for ClaudeQuotaCache {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
#[path = "claude_quota_tests.rs"]
mod claude_quota_tests;
