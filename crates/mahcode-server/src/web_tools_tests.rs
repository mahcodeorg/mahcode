use std::path::PathBuf;
use std::sync::Arc;

use mahcode_core::tool::{AsyncTool, ToolContext, ToolError, ToolRegistry};
use mahcode_core::{MessageId, SessionId};
use serde_json::json;

use super::{
    WebCrawlTool, WebFetchTool, WebScreenshotTool, WebSearchTool, cap_fetch_response,
    validate_web_url,
};
use crate::web_provider::{FetchResponse, WebProvider};

#[tokio::test]
async fn only_public_absolute_http_and_https_urls_are_accepted() {
    assert!(validate_web_url("https://8.8.8.8/a?q=1").await.is_ok());
    assert!(
        validate_web_url("http://[2001:4860:4860::8888]/page")
            .await
            .is_ok()
    );
    for value in [
        "",
        "/relative",
        "file:///etc/passwd",
        "javascript:alert(1)",
        "https:///missing-host",
        "http://127.0.0.1/page",
        "http://10.0.0.1/page",
        "http://169.254.169.254/latest/meta-data/",
        "http://[::1]/page",
        "http://router.local/page",
    ] {
        assert!(validate_web_url(value).await.is_err(), "accepted {value:?}");
    }
}

#[test]
fn native_registry_exposes_only_mahcode_web_tool_names() {
    let provider = Arc::new(WebProvider::disabled("test"));
    let mut registry = ToolRegistry::new();
    registry.register(Arc::new(WebSearchTool::new(Arc::clone(&provider))));
    registry.register(Arc::new(WebFetchTool::new(Arc::clone(&provider))));
    registry.register(Arc::new(WebCrawlTool::new(Arc::clone(&provider))));
    registry.register(Arc::new(WebScreenshotTool::new(provider)));

    for name in ["web_search", "web_fetch", "web_crawl", "web_screenshot"] {
        let tool = registry.get(name).expect("Mahcode web tool is registered");
        assert_eq!(tool.name(), name);
        assert!(!tool.description().to_lowercase().contains("mcp"));
        assert!(!tool.description().contains("DonSeTch"));
    }
    for name in ["search", "fetch", "crawl", "screenshot"] {
        assert!(registry.get(name).is_none());
    }
}

#[tokio::test]
async fn unavailable_provider_returns_actionable_error_and_invalid_url_is_rejected() {
    let provider = Arc::new(WebProvider::disabled(
        "installation failed; retry by restarting Mahcode",
    ));
    let tool = WebFetchTool::new(Arc::clone(&provider));
    let ctx = ToolContext::new(SessionId::new(), MessageId::new(), PathBuf::from("."));
    let invalid = tool
        .execute(&ctx, "call-1", json!({"url":"file:///etc/passwd"}))
        .await
        .expect_err("unsafe scheme is rejected before provider use");
    assert!(matches!(invalid, ToolError::InvalidArguments(_)));

    let failed = WebSearchTool::new(provider)
        .execute(&ctx, "call-2", json!({"query":"rust error handling"}))
        .await
        .expect_err("an unavailable backend fails without breaking the session");
    assert!(
        matches!(failed, ToolError::ExecutionFailed(message) if message.contains("installation failed"))
    );
}

#[test]
fn fetch_content_cap_preserves_partial_state_and_continuation_offset() {
    let response = FetchResponse {
        url: Some("https://example.com/".into()),
        title: Some("Example".into()),
        markdown: "abcdef".into(),
        content_complete: true,
        ..FetchResponse::default()
    };
    let capped = cap_fetch_response(response, 10, 3);
    assert_eq!(capped.markdown, "abc");
    assert!(!capped.content_complete);
    assert!(capped.partial);
    assert_eq!(capped.read_status.as_deref(), Some("partial"));
    assert_eq!(capped.next_offset, Some(13));
    assert_eq!(capped.warnings.len(), 1);
}
