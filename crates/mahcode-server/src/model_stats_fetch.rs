//! HTTP client for fetching language model benchmarks from the Artificial Analysis API.
//!
//! Fetches all pages of `/api/v2/language/models/free` and normalizes nullable fields.
//! The API key is never included in errors, logs, or `Debug` output.

use std::time::Duration;

use serde::{Deserialize, Serialize};

pub const DEFAULT_BASE_URL: &str = "https://artificialanalysis.ai";
const FREE_PATH: &str = "/api/v2/language/models/free";
const REQUEST_TIMEOUT: Duration = Duration::from_secs(20);
const MAX_PAGES: u32 = 50;
const DEFAULT_RATE_LIMIT_SECS: u64 = 900;
const MIN_RATE_LIMIT_SECS: u64 = 60;
const MAX_RATE_LIMIT_SECS: u64 = 86_400;

/// Normalized benchmark entry returned to clients and cached on disk.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ModelStatEntry {
    pub slug: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub creator: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub intelligence_index: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub coding_index: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agentic_index: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_tokens_per_second: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ttft_seconds: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub price_in: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub price_out: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub release_date: Option<String>,
}

#[derive(Debug, Deserialize)]
struct ApiResponse {
    #[serde(default)]
    tier: Option<String>,
    #[serde(default)]
    pagination: Option<ApiPagination>,
    #[serde(default)]
    data: Vec<ApiModel>,
}

#[derive(Debug, Deserialize)]
struct ApiPagination {
    #[serde(default)]
    page: Option<u32>,
    #[serde(default)]
    total_pages: Option<u32>,
    #[serde(default)]
    has_more: Option<bool>,
}

#[derive(Debug, Deserialize)]
struct ApiModel {
    #[serde(default)]
    slug: Option<String>,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    model_creator: Option<ApiCreator>,
    #[serde(default)]
    release_date: Option<String>,
    #[serde(default)]
    evaluations: Option<ApiEvaluations>,
    #[serde(default)]
    performance: Option<ApiPerformance>,
    #[serde(default)]
    pricing: Option<ApiPricing>,
}

#[derive(Debug, Deserialize)]
struct ApiCreator {
    #[serde(default)]
    name: Option<String>,
}

#[derive(Debug, Deserialize)]
struct ApiEvaluations {
    #[serde(default)]
    artificial_analysis_intelligence_index: Option<f64>,
    #[serde(default)]
    artificial_analysis_coding_index: Option<f64>,
    #[serde(default)]
    artificial_analysis_agentic_index: Option<f64>,
}

#[derive(Debug, Deserialize)]
struct ApiPerformance {
    #[serde(default)]
    median_output_tokens_per_second: Option<f64>,
    #[serde(default)]
    median_time_to_first_token_seconds: Option<f64>,
}

#[derive(Debug, Deserialize)]
struct ApiPricing {
    #[serde(default)]
    price_1m_input_tokens: Option<f64>,
    #[serde(default)]
    price_1m_output_tokens: Option<f64>,
}

pub(crate) enum FetchOutcome {
    Success {
        tier: String,
        models: Vec<ModelStatEntry>,
    },
    RateLimited {
        retry_after_secs: u64,
        message: String,
    },
    Error(String),
}

pub(crate) fn build_client() -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .user_agent("mahcode")
        .redirect(reqwest::redirect::Policy::none())
        .timeout(REQUEST_TIMEOUT)
        .build()
        .map_err(|e| format!("Failed to build HTTP client: {e}"))
}

fn sanitize_error(err: reqwest::Error, api_key: &str) -> String {
    let raw = err.without_url().to_string();
    if api_key.is_empty() {
        raw
    } else {
        raw.replace(api_key, "[REDACTED]")
    }
}

fn parse_retry_after(headers: &reqwest::header::HeaderMap) -> u64 {
    headers
        .get(reqwest::header::RETRY_AFTER)
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.trim().parse::<u64>().ok())
        .map(|s| s.clamp(MIN_RATE_LIMIT_SECS, MAX_RATE_LIMIT_SECS))
        .unwrap_or(DEFAULT_RATE_LIMIT_SECS)
}

fn map_model(item: ApiModel) -> Option<ModelStatEntry> {
    let slug = item.slug.as_deref().map(str::trim).unwrap_or("");
    if slug.is_empty() {
        return None;
    }
    let name = item
        .name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(slug)
        .to_string();
    let creator = item
        .model_creator
        .and_then(|c| c.name)
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let release_date = item
        .release_date
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let evals = item.evaluations;
    let perf = item.performance;
    let price = item.pricing;

    Some(ModelStatEntry {
        slug: slug.to_string(),
        name,
        creator,
        intelligence_index: evals
            .as_ref()
            .and_then(|e| e.artificial_analysis_intelligence_index),
        coding_index: evals.as_ref().and_then(|e| e.artificial_analysis_coding_index),
        agentic_index: evals
            .as_ref()
            .and_then(|e| e.artificial_analysis_agentic_index),
        output_tokens_per_second: perf
            .as_ref()
            .and_then(|p| p.median_output_tokens_per_second),
        ttft_seconds: perf
            .as_ref()
            .and_then(|p| p.median_time_to_first_token_seconds),
        price_in: price.as_ref().and_then(|p| p.price_1m_input_tokens),
        price_out: price.as_ref().and_then(|p| p.price_1m_output_tokens),
        release_date,
    })
}

/// Fetch all pages from `{base_url}/api/v2/language/models/free`.
pub(crate) async fn fetch_all_pages(
    client: &reqwest::Client,
    base_url: &str,
    api_key: &str,
) -> FetchOutcome {
    let base = base_url.trim_end_matches('/');
    let mut page: u32 = 1;
    let mut tier = "free".to_string();
    let mut models = Vec::new();

    loop {
        if page > MAX_PAGES {
            break;
        }
        let url = format!("{base}{FREE_PATH}?page={page}");
        let resp = match client.get(&url).header("x-api-key", api_key).send().await {
            Ok(r) => r,
            Err(e) => {
                return FetchOutcome::Error(format!(
                    "Request failed: {}",
                    sanitize_error(e, api_key)
                ));
            }
        };
        let status = resp.status();
        if status == reqwest::StatusCode::TOO_MANY_REQUESTS {
            let retry_after_secs = parse_retry_after(resp.headers());
            return FetchOutcome::RateLimited {
                retry_after_secs,
                message: format!(
                    "Rate limited by Artificial Analysis (429); backing off for {retry_after_secs}s"
                ),
            };
        }
        if status == reqwest::StatusCode::UNAUTHORIZED || status == reqwest::StatusCode::FORBIDDEN {
            return FetchOutcome::Error(format!("API key rejected ({})", status.as_u16()));
        }
        if !status.is_success() {
            return FetchOutcome::Error(format!(
                "Artificial Analysis API returned {}",
                status.as_u16()
            ));
        }

        let parsed: ApiResponse = match resp.json().await {
            Ok(v) => v,
            Err(e) => {
                return FetchOutcome::Error(format!(
                    "Invalid response from Artificial Analysis: {}",
                    sanitize_error(e, api_key)
                ));
            }
        };
        if let Some(t) = parsed.tier.filter(|s| !s.trim().is_empty()) {
            tier = t;
        }
        for item in parsed.data {
            if let Some(entry) = map_model(item) {
                models.push(entry);
            }
        }

        let has_more = parsed
            .pagination
            .as_ref()
            .and_then(|p| {
                p.has_more.or_else(|| {
                    let cur = p.page.unwrap_or(page);
                    p.total_pages.map(|total| cur < total)
                })
            })
            .unwrap_or(false);
        if !has_more {
            break;
        }
        page += 1;
    }

    FetchOutcome::Success { tier, models }
}
