//! Codex (ChatGPT subscription) quota meter backend.
//!
//! Codex records the account's live `rate_limits` in every `token_count`
//! event of its rollout files (see [`crate::codex_rollout`]). The newest
//! snapshot across the most recently modified rollouts is mapped onto the
//! shared [`QuotaSummary`] shape: `primary` (5-hour window) and `secondary`
//! (weekly window) become buckets of one "All models" group.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use chrono::{DateTime, SecondsFormat, Utc};
use serde_json::Value;

use crate::antigravity_quota::{QuotaBucket, QuotaGroup, QuotaSnapshot, QuotaSummary};
use crate::codex_rollout::{TAIL_BYTES, last_rate_limits, read_tail, recent_rollouts, sessions_dir};

/// How long a scan result is served without rescanning.
const QUOTA_TTL: Duration = Duration::from_secs(60);
/// Rollout files inspected per scan.
const RECENT_FILES: usize = 5;

/// Window label for `window_minutes` (`5h`, `weekly`, else e.g. `90m`).
pub(crate) fn window_label(minutes: Option<u64>, fallback: &str) -> String {
    match minutes {
        Some(300) => "5h".to_string(),
        Some(10080) => "weekly".to_string(),
        Some(m) if m > 0 && m % 1440 == 0 => format!("{}d", m / 1440),
        Some(m) if m > 0 && m % 60 == 0 => format!("{}h", m / 60),
        Some(m) if m > 0 => format!("{m}m"),
        _ => fallback.to_string(),
    }
}

/// Reset instant of a window: `resets_at` (epoch seconds) or, for older
/// Codex, `resets_in_seconds` relative to the event timestamp (`observed`).
pub(crate) fn reset_time(window: &Value, observed: Option<DateTime<Utc>>) -> Option<String> {
    let at = match window.get("resets_at").and_then(Value::as_i64) {
        Some(secs) => DateTime::<Utc>::from_timestamp(secs, 0)?,
        None => {
            let secs = window.get("resets_in_seconds").and_then(Value::as_i64)?;
            observed? + chrono::Duration::seconds(secs)
        }
    };
    Some(at.to_rfc3339_opts(SecondsFormat::Secs, true))
}

fn bucket(id: &str, window: &Value, fallback: &str, observed: Option<DateTime<Utc>>) -> Option<QuotaBucket> {
    let used = window.get("used_percent").and_then(Value::as_f64)?;
    let label = window_label(window.get("window_minutes").and_then(Value::as_u64), fallback);
    let display = match label.as_str() {
        "5h" => "5-hour limit".to_string(),
        "weekly" => "Weekly limit".to_string(),
        other => format!("{other} limit"),
    };
    Some(QuotaBucket {
        bucket_id: id.to_string(),
        display_name: display,
        description: None,
        window: label,
        remaining_fraction: (1.0 - used / 100.0).clamp(0.0, 1.0),
        reset_time: reset_time(window, observed),
        multiplier: None,
    })
}

/// Map a Codex `rate_limits` object onto the shared summary; `None` when it
/// holds no usable window.
pub(crate) fn summary_from_rate_limits(limits: &Value, timestamp: Option<&str>) -> Option<QuotaSummary> {
    let observed = timestamp
        .and_then(|t| DateTime::parse_from_rfc3339(t).ok())
        .map(|t| t.with_timezone(&Utc));
    let buckets: Vec<QuotaBucket> = [("primary", "5h"), ("secondary", "weekly")]
        .into_iter()
        .filter_map(|(key, fallback)| bucket(key, limits.get(key)?, fallback, observed))
        .collect();
    if buckets.is_empty() {
        return None;
    }
    let description = limits.get("plan_type").and_then(Value::as_str).map(|p| format!("ChatGPT {p} plan"));
    Some(QuotaSummary {
        groups: vec![QuotaGroup { display_name: "All models".to_string(), description: None, buckets }],
        description,
        notes: Vec::new(),
    })
}

/// Newest rate-limit summary across the recent rollouts under `sessions`.
pub(crate) fn scan(sessions: &Path) -> Option<QuotaSummary> {
    recent_rollouts(sessions, RECENT_FILES).into_iter().find_map(|path| {
        let text = read_tail(&path, TAIL_BYTES)?;
        let (limits, ts) = last_rate_limits(&text)?;
        summary_from_rate_limits(&limits, ts.as_deref())
    })
}

/// Snapshot for `sessions` (no caching).
pub(crate) fn snapshot_from(sessions: Option<&Path>, now: DateTime<Utc>) -> QuotaSnapshot {
    match sessions.and_then(scan) {
        Some(summary) => QuotaSnapshot::from_summary(summary, now, false),
        None => QuotaSnapshot::unavailable(),
    }
}

/// Short-TTL cache over [`snapshot_from`] for the default `$CODEX_HOME`.
pub struct CodexQuotaCache {
    sessions: Option<PathBuf>,
    last: Mutex<Option<(std::time::Instant, QuotaSnapshot)>>,
}

impl CodexQuotaCache {
    pub(crate) fn with_sessions(sessions: Option<PathBuf>) -> Self {
        Self { sessions, last: Mutex::new(None) }
    }

    pub fn shared() -> &'static Self {
        static SHARED: OnceLock<CodexQuotaCache> = OnceLock::new();
        SHARED.get_or_init(|| Self::with_sessions(sessions_dir()))
    }

    /// Cached snapshot, rescanning the rollouts at most every [`QUOTA_TTL`].
    pub async fn get(&'static self) -> QuotaSnapshot {
        if let Ok(last) = self.last.lock()
            && let Some((at, snap)) = last.as_ref()
            && at.elapsed() < QUOTA_TTL
        {
            return snap.clone();
        }
        let sessions = self.sessions.clone();
        let snap = tokio::task::spawn_blocking(move || snapshot_from(sessions.as_deref(), Utc::now()))
            .await
            .unwrap_or_else(|_| QuotaSnapshot::unavailable());
        if let Ok(mut last) = self.last.lock() {
            *last = Some((std::time::Instant::now(), snap.clone()));
        }
        snap
    }
}

#[cfg(test)]
#[path = "codex_quota_tests.rs"]
mod codex_quota_tests;
