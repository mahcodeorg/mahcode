use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProviderStatus {
    Installing,
    Ready { version: String },
    Unavailable { reason: String },
}

impl std::fmt::Display for ProviderStatus {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Installing => f.write_str("installation and health check in progress"),
            Self::Ready { version } => write!(f, "ready (DonSeTch {version})"),
            Self::Unavailable { reason } => write!(f, "unavailable: {reason}"),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct SearchRequest {
    pub query: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub limit: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cursor: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct FetchRequest {
    pub url: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cursor: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub offset: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_chars: Option<usize>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct CrawlRequest {
    pub url: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_pages: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cursor: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ScreenshotRequest {
    pub url: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub full_page: Option<bool>,
}

macro_rules! arguments {
    ($ty:ty) => {
        impl $ty {
            pub(crate) fn into_arguments(self) -> Value {
                serde_json::to_value(self).unwrap_or_else(|_| json!({}))
            }
        }
    };
}
arguments!(ScreenshotRequest);

impl SearchRequest {
    pub(crate) fn into_arguments(self) -> Value {
        let mut arguments = serde_json::Map::new();
        arguments.insert("query".into(), Value::String(self.query));
        arguments.insert("max_results".into(), json!(self.limit.unwrap_or(7)));
        Value::Object(arguments)
    }
}

impl FetchRequest {
    pub(crate) fn into_arguments(self) -> Value {
        let mut arguments = serde_json::Map::new();
        arguments.insert("url".into(), Value::String(self.url));
        if let Some(offset) = self.offset {
            arguments.insert("offset".into(), json!(offset));
        }
        if let Some(max_chars) = self.max_chars {
            arguments.insert("max_chars".into(), json!(max_chars));
        }
        Value::Object(arguments)
    }
}

impl CrawlRequest {
    pub(crate) fn into_arguments(self) -> Value {
        let mut arguments = serde_json::Map::new();
        if let Some(resume) = self.cursor {
            // DonSeTch's continuation schema accepts `resume` instead of `url`.
            arguments.insert("resume".into(), Value::String(resume));
        } else if !self.url.is_empty() {
            arguments.insert("url".into(), Value::String(self.url));
        }
        if let Some(max_pages) = self.max_pages {
            arguments.insert("max_pages".into(), json!(max_pages));
        }
        Value::Object(arguments)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct SearchResponse {
    pub results: Vec<SearchResult>,
    pub metadata: Value,
    pub next_cursor: Option<String>,
    pub text: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct SearchResult {
    pub title: String,
    pub url: String,
    pub snippet: String,
    pub source: Option<String>,
    pub score: Option<f64>,
    pub consensus: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct FetchResponse {
    pub url: Option<String>,
    pub title: Option<String>,
    pub markdown: String,
    pub partial: bool,
    pub content_complete: bool,
    pub read_status: Option<String>,
    pub warnings: Vec<String>,
    pub metadata: Value,
    pub next_cursor: Option<String>,
    pub next_offset: Option<usize>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct CrawlResponse {
    pub pages: Vec<CrawlPage>,
    pub metadata: Value,
    pub next_cursor: Option<String>,
    pub complete: bool,
    pub text: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct CrawlPage {
    pub url: String,
    pub title: Option<String>,
    pub markdown: String,
    pub partial: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ScreenshotResponse {
    pub url: Option<String>,
    pub mime_type: String,
    /// Raw image bytes are deliberately separate from model-facing text.
    pub bytes: Vec<u8>,
    pub metadata: Value,
}
