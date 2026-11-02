//! Web endpoint handlers and response normalization for the REST API.

use axum::Json;
use axum::body::Body;
use axum::extract::State;
use axum::http::header::CONTENT_TYPE;
use axum::http::{HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use serde::Deserialize;

use crate::routes::AppState;
use crate::web_provider::{
    CrawlRequest, FetchRequest, ProviderStatus, ScreenshotRequest, SearchRequest, WebProvider,
};
use crate::web_tools::{cap_fetch_response, status_json, validate_web_url};

pub(crate) const WEB_QUERY_MAX_CHARS: usize = 4_000;
pub(crate) const WEB_RESULT_MAX: u32 = 10;
pub(crate) const WEB_FETCH_MAX_CHARS: usize = 40_000;
pub(crate) const WEB_FETCH_MAX_OFFSET: usize = 2_000_000;
pub(crate) const WEB_CRAWL_MAX_PAGES: u32 = 10;
pub(crate) const WEB_CURSOR_MAX_CHARS: usize = 4_096;

pub fn normalized_search_results(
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

pub fn normalized_web_fetch_response(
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
pub(crate) struct WebSearchRequest {
    pub(crate) query: String,
    pub(crate) limit: Option<u32>,
}

#[derive(Deserialize)]
pub(crate) struct WebFetchRequest {
    pub(crate) url: String,
    pub(crate) offset: Option<usize>,
    pub(crate) max_chars: Option<usize>,
    pub(crate) next_cursor: Option<String>,
}

#[derive(Deserialize)]
pub(crate) struct WebCrawlRequest {
    pub(crate) url: String,
    pub(crate) max_pages: Option<u32>,
}

#[derive(Deserialize)]
pub(crate) struct WebScreenshotRequest {
    pub(crate) url: String,
    pub(crate) full_page: Option<bool>,
}

pub(crate) async fn web_status(State(state): State<AppState>) -> Json<serde_json::Value> {
    Json(status_json(state.web_provider.status().await))
}

pub(crate) async fn web_search(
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

pub(crate) async fn web_fetch(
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

pub(crate) async fn web_crawl(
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

pub(crate) async fn web_screenshot(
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
