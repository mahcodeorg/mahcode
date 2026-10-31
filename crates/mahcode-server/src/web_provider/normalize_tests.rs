use serde_json::json;

use super::normalize;

#[test]
fn search_keeps_results_source_health_and_pagination_metadata() {
    let response = normalize::search(json!({
        "structuredContent": {
            "results": [{"title":"Go","url":"https://go.dev","snippet":"Guide","score":0.91,"consensus":"3 engines"}],
            "metadata": {"available_sources":["one"],"unavailable_sources":["two"]},
            "next_cursor":"page-2"
        }
    })).unwrap();
    assert_eq!(response.results[0].url, "https://go.dev");
    assert_eq!(response.results[0].score, Some(0.91));
    assert_eq!(response.next_cursor.as_deref(), Some("page-2"));
    assert_eq!(response.metadata["unavailable_sources"][0], "two");
}

#[test]
fn text_metadata_envelope_is_split_from_search_text() {
    let response = normalize::search(json!({"content":[{"type":"text","text":"[meta]\n{\"available_sources\":[\"alpha\"],\"next_cursor\":\"next\"}\n\n# Results"}]})).unwrap();
    assert_eq!(response.text, "# Results");
    assert_eq!(response.next_cursor.as_deref(), Some("next"));
    assert_eq!(response.metadata["available_sources"][0], "alpha");
}

#[test]
fn actual_donsetch_search_shape_uses_debug_results_and_retains_degraded_metadata() {
    let response = normalize::search(json!({
        "_meta": {"com.donsetch/search-debug": {"results": [{
            "title":"Effective Go", "url":"https://go.dev/doc/effective_go",
            "snippet":"Official Go guidance", "score":0.95, "consensus":"3 engines"
        }]}},
        "content": [{"type":"text","text":"[meta] {\"degraded\":true,\"ok\":true,\"results\":[{\"url\":\"https://third-party.test\",\"source_type\":\"web\",\"rank\":1,\"handle\":\"opaque\"}]}\\n\\n# Results"}]
    })).unwrap();
    assert_eq!(response.results.len(), 1);
    assert_eq!(response.results[0].title, "Effective Go");
    assert_eq!(response.results[0].url, "https://go.dev/doc/effective_go");
    assert_eq!(response.results[0].score, Some(0.95));
    assert_eq!(response.metadata["degraded"], true);
}

#[test]
fn actual_donsetch_failure_metadata_is_an_error_not_an_empty_search() {
    let error = normalize::search(json!({
        "result":{"code":"search.invalid"},
        "isError":false,
        "content":[{"type":"text","text":"[meta] {\"ok\":false,\"code\":\"search.invalid\",\"error\":\"invalid query\"}"}]
    })).unwrap_err();
    assert!(error.to_string().contains("search.invalid"));
    assert!(error.to_string().contains("invalid query"));
}

#[test]
fn fetch_preserves_partial_read_state_and_offset() {
    let response = normalize::fetch(json!({"structuredContent": {
        "url":"https://example.test", "markdown":"part", "partial":true,
        "read_status":"partial", "warnings":["page limit"], "next_offset":42,
        "metadata":{"source":"reader"}
    }}))
    .unwrap();
    assert!(response.partial);
    assert!(!response.content_complete);
    assert_eq!(response.read_status.as_deref(), Some("partial"));
    assert_eq!(response.next_offset, Some(42));
    assert_eq!(response.warnings, ["page limit"]);
}

#[test]
fn fetch_derives_partial_flag_from_read_status() {
    let response = normalize::fetch(
        json!({"structuredContent":{"read_status":"partial","markdown":"first page"}}),
    )
    .unwrap();
    assert!(response.partial);
    assert!(!response.content_complete);
}

#[test]
fn crawl_keeps_resume_cursor_and_screenshot_bytes_are_decoded_separately() {
    let crawl = normalize::crawl(json!({"structuredContent":{"pages":[{"url":"https://a","markdown":"x"}],"next_cursor":"resume"}})).unwrap();
    assert!(!crawl.complete);
    assert_eq!(crawl.next_cursor.as_deref(), Some("resume"));
    let screenshot = normalize::screenshot(
        json!({"structuredContent":{"url":"https://a","mime_type":"image/png","data":"aGVsbG8="}}),
    )
    .unwrap();
    assert_eq!(screenshot.mime_type, "image/png");
    assert_eq!(screenshot.bytes, b"hello");
}

#[test]
fn actual_donsetch_crawl_envelope_retains_pages_completion_and_resume_token() {
    let response = normalize::crawl(json!({
        "content": [{"type":"text","text":"[meta] {\"ok\":true,\"complete\":false,\"resume\":\"crawl-next-token\",\"stop\":\"page limit\",\"pages\":[{\"url\":\"https://example.test/next\",\"title\":\"Next page\",\"markdown\":\"partial body\",\"partial\":null,\"content_complete\":false,\"next_offset\":1000}]}\n\n# Crawl summary"}]
    })).unwrap();

    assert_eq!(response.pages.len(), 1);
    assert_eq!(response.pages[0].url, "https://example.test/next");
    assert!(response.pages[0].partial);
    assert!(!response.complete);
    assert_eq!(response.next_cursor.as_deref(), Some("crawl-next-token"));
    assert_eq!(response.metadata["stop"], "page limit");
}

#[test]
fn actual_donsetch_fetch_envelope_supplies_url_and_partial_state() {
    let response = normalize::fetch(json!({
        "content": [{"type":"text","text":"[meta] {\"ok\":true,\"url\":\"https://example.test/article\",\"title\":\"Article\",\"partial\":true,\"next_offset\":300}\n\nPage body"}]
    })).unwrap();

    assert_eq!(
        response.url.as_deref(),
        Some("https://example.test/article")
    );
    assert_eq!(response.title.as_deref(), Some("Article"));
    assert!(response.partial);
    assert_eq!(response.next_offset, Some(300));
}

#[test]
fn actual_fetch_content_ok_false_and_next_action_are_exposed_as_unresolved() {
    let response = normalize::fetch(json!({
        "content": [{"type":"text","text":"[meta] {\"ok\":true,\"content_ok\":false,\"url\":\"https://example.test/source\",\"next_action\":\"Try the canonical page URL\"}\\n\\nNo reliable body"}]
    })).unwrap();

    assert!(response.partial);
    assert!(!response.content_complete);
    assert_eq!(response.read_status.as_deref(), Some("unresolved"));
    assert_eq!(response.url.as_deref(), Some("https://example.test/source"));
    assert!(
        response
            .warnings
            .iter()
            .any(|warning| warning.contains("canonical page URL"))
    );
    assert_eq!(
        response.metadata["next_action"],
        "Try the canonical page URL"
    );
}

#[test]
fn actual_fetch_thin_envelope_is_not_reported_as_complete() {
    let response = normalize::fetch(json!({
        "content": [{"type":"text","text":"[meta] {\"ok\":true,\"thin\":true,\"url\":\"https://example.test/thin\",\"next_action\":{\"tool\":\"web_fetch\",\"offset\":100}}\\n\\nShort extraction"}]
    })).unwrap();

    assert!(response.partial);
    assert!(!response.content_complete);
    assert_eq!(response.read_status.as_deref(), Some("thin"));
    assert!(
        response
            .warnings
            .iter()
            .any(|warning| warning.contains("web_fetch"))
    );
    assert_eq!(response.metadata["next_action"]["offset"], 100);
}

#[test]
fn invalid_screenshot_mime_or_data_is_rejected() {
    assert!(
        normalize::screenshot(
            json!({"structuredContent":{"mime_type":"text/html","data":"aGVsbG8="}})
        )
        .is_err()
    );
    assert!(
        normalize::screenshot(json!({"structuredContent":{"mime_type":"image/png","data":"***"}}))
            .is_err()
    );
}
