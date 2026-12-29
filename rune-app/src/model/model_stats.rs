//! Artificial Analysis model statistics: API client, fixture loading, and slug matching.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use serde::{Deserialize, Serialize};

use super::api::Client;
use super::picker::Effort;
use super::source::Source;

const TIMEOUT: Duration = Duration::from_secs(30);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum KeySource {
    Settings,
    Global,
    #[default]
    None,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum RefreshInterval {
    #[serde(rename = "1h")]
    OneHour,
    #[default]
    #[serde(rename = "6h")]
    SixHours,
    #[serde(rename = "12h")]
    TwelveHours,
    #[serde(rename = "24h")]
    TwentyFourHours,
    #[serde(rename = "manual")]
    Manual,
}

impl RefreshInterval {
    pub const ALL: [Self; 5] = [
        Self::OneHour,
        Self::SixHours,
        Self::TwelveHours,
        Self::TwentyFourHours,
        Self::Manual,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::OneHour => "1h",
            Self::SixHours => "6h",
            Self::TwelveHours => "12h",
            Self::TwentyFourHours => "24h",
            Self::Manual => "manual",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::OneHour => "Every 1 hour",
            Self::SixHours => "Every 6 hours",
            Self::TwelveHours => "Every 12 hours",
            Self::TwentyFourHours => "Every 24 hours",
            Self::Manual => "Manual only",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim() {
            "1h" => Some(Self::OneHour),
            "6h" => Some(Self::SixHours),
            "12h" => Some(Self::TwelveHours),
            "24h" => Some(Self::TwentyFourHours),
            "manual" => Some(Self::Manual),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ModelStatEntry {
    pub slug: String,
    pub name: String,
    pub creator: Option<String>,
    pub intelligence_index: Option<f64>,
    pub coding_index: Option<f64>,
    pub agentic_index: Option<f64>,
    pub output_tokens_per_second: Option<f64>,
    pub ttft_seconds: Option<f64>,
    pub price_in: Option<f64>,
    pub price_out: Option<f64>,
    pub release_date: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ModelStatsResponse {
    pub enabled: bool,
    pub key_source: KeySource,
    pub has_settings_key: bool,
    pub has_global_key: bool,
    pub tier: Option<String>,
    pub fetched_at: Option<String>,
    pub next_refresh_at: Option<String>,
    pub refresh_interval: RefreshInterval,
    pub last_error: Option<String>,
    pub models: Vec<ModelStatEntry>,
}

#[derive(Clone, Default, PartialEq, Eq, Serialize)]
pub struct ModelStatsSettingsPatch {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub api_key: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub refresh_interval: Option<String>,
}

impl std::fmt::Debug for ModelStatsSettingsPatch {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ModelStatsSettingsPatch")
            .field("api_key", &self.api_key.as_ref().map(|_| "[REDACTED]"))
            .field("enabled", &self.enabled)
            .field("refresh_interval", &self.refresh_interval)
            .finish()
    }
}

pub fn parse_model_stats(body: &str) -> Result<ModelStatsResponse, String> {
    serde_json::from_str(body).map_err(|e| format!("Invalid model stats JSON: {e}"))
}

fn call_json<B: Serialize>(
    client: &Client,
    method: &str,
    path: &str,
    body: Option<&B>,
) -> Result<ModelStatsResponse, String> {
    let url = format!("{}{path}", client.base);
    let timeout = Some(TIMEOUT);
    let payload = body
        .map(serde_json::to_string)
        .transpose()
        .map_err(|e| e.to_string())?;
    let response = match method {
        "GET" => client
            .agent
            .get(&url)
            .config()
            .http_status_as_error(false)
            .timeout_global(timeout)
            .build()
            .call(),
        "PUT" => {
            let req = client
                .agent
                .put(&url)
                .config()
                .http_status_as_error(false)
                .timeout_global(timeout)
                .build();
            match payload {
                Some(s) => req.content_type("application/json").send(s),
                None => req.send_empty(),
            }
        }
        "POST" => {
            let req = client
                .agent
                .post(&url)
                .config()
                .http_status_as_error(false)
                .timeout_global(timeout)
                .build();
            match payload {
                Some(s) => req.content_type("application/json").send(s),
                None => req.send_empty(),
            }
        }
        _ => return Err(format!("Unsupported HTTP method {method}")),
    };
    let mut resp = response.map_err(|e| e.to_string())?;
    let status = resp.status().as_u16();
    let text = resp.body_mut().read_to_string().unwrap_or_default();
    if !(200..300).contains(&status) {
        let msg = serde_json::from_str::<serde_json::Value>(&text)
            .ok()
            .and_then(|v| {
                ["message", "detail", "error"]
                    .iter()
                    .find_map(|k| v.get(*k).and_then(|x| x.as_str()).map(str::to_owned))
            })
            .unwrap_or_else(|| format!("The daemon answered {status}"));
        return Err(msg);
    }
    parse_model_stats(&text)
}

pub fn fetch_model_stats(source: &Source) -> Result<ModelStatsResponse, String> {
    match source {
        Source::Daemon(client) => call_json::<()>(client, "GET", "/api/model-stats", None),
        Source::Fixtures(dir) => {
            if let Ok(err) = std::fs::read_to_string(dir.join("model_stats.error")) {
                return Err(err.trim().to_owned());
            }
            let path = dir.join("model_stats.json");
            match std::fs::read_to_string(&path) {
                Ok(body) => parse_model_stats(&body),
                Err(_) => Ok(ModelStatsResponse::default()),
            }
        }
    }
}

pub fn save_model_stats_settings(
    source: &Source,
    patch: &ModelStatsSettingsPatch,
) -> Result<ModelStatsResponse, String> {
    match source {
        Source::Daemon(client) => {
            call_json(client, "PUT", "/api/model-stats/settings", Some(patch))
        }
        Source::Fixtures(_) => Err("Saved responses are read only".to_owned()),
    }
}

pub fn refresh_model_stats(source: &Source) -> Result<ModelStatsResponse, String> {
    match source {
        Source::Daemon(client) => call_json::<()>(client, "POST", "/api/model-stats/refresh", None),
        Source::Fixtures(_) => Err("Saved responses are read only".to_owned()),
    }
}

/// Normalize a model id or AA slug: lowercase, strip provider prefixes (`a/b/c` -> `c`),
/// strip `#effort` and `:tag` suffixes, and convert `.` and `_` to `-`.
pub fn normalize_slug(raw: &str) -> String {
    let without_effort = raw.split('#').next().unwrap_or(raw).trim();
    let without_provider = without_effort.rsplit('/').next().unwrap_or(without_effort);
    let without_tag = without_provider
        .split(':')
        .next()
        .unwrap_or(without_provider);
    without_tag.to_ascii_lowercase().replace(['.', '_'], "-")
}

fn effort_suffixes(effort: Effort) -> &'static [&'static str] {
    match effort {
        Effort::Low => &["-low"],
        Effort::Medium => &["-medium", "-med"],
        Effort::High => &["-high"],
        Effort::Max => &["-xhigh", "-x-high", "-max"],
    }
}

static MATCH_CALLS: AtomicUsize = AtomicUsize::new(0);

/// Number of times the slug matcher has run (for verifying once-per-arrival caching).
pub fn match_call_count() -> usize {
    MATCH_CALLS.load(Ordering::Relaxed)
}

/// Find the index of the best matching Artificial Analysis entry for `model_id` and optional `effort`.
/// Tries effort-specific slug variants first when `effort` is given, then falls back to the base slug.
pub fn match_model_stat_index(
    model_id: &str,
    effort: Option<Effort>,
    stats: &[ModelStatEntry],
) -> Option<usize> {
    MATCH_CALLS.fetch_add(1, Ordering::Relaxed);
    if stats.is_empty() {
        return None;
    }
    let base = normalize_slug(model_id);
    if base.is_empty() {
        return None;
    }

    if let Some(eff) = effort {
        for suffix in effort_suffixes(eff) {
            let candidate = format!("{base}{suffix}");
            if let Some(idx) = stats
                .iter()
                .position(|e| normalize_slug(&e.slug) == candidate)
            {
                return Some(idx);
            }
        }
    }

    stats.iter().position(|e| normalize_slug(&e.slug) == base)
}

/// Find the best matching Artificial Analysis entry for `model_id` and optional `effort`.
/// Tries effort-specific slug variants first when `effort` is given, then falls back to the base slug.
pub fn match_model_stat<'a>(
    model_id: &str,
    effort: Option<Effort>,
    stats: &'a [ModelStatEntry],
) -> Option<&'a ModelStatEntry> {
    match_model_stat_index(model_id, effort, stats).map(|idx| &stats[idx])
}

#[cfg(test)]
#[path = "model_stats_tests.rs"]
mod tests;
