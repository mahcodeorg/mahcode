use std::sync::Arc;
use axum::http::{Method, StatusCode};
use serde_json::json;
use tempfile::TempDir;
use tower::ServiceExt;

use crate::Database;
use crate::TranscriptManager;
use crate::routes::{AppState, build_router};

#[test]
fn web_search_metadata_fills_source_type_and_null_consensus_is_omitted() {
    let results = vec![json!({
        "title":"Go docs",
        "url":"https://go.dev/doc/",
        "snippet":"Official documentation",
        "source":null,
        "consensus":null,
    })];
    let metadata = json!({"results":[{
        "url":"https://go.dev/doc/",
        "source_type":"official",
    }]});
    let normalized = crate::routes::normalized_search_results(&results, &metadata);
    assert_eq!(normalized[0]["source_type"], "official");
    assert!(normalized[0].get("consensus").is_none());
}

#[test]
fn web_fetch_omits_null_continuations_and_falls_back_from_null_url() {
    let normalized = crate::routes::normalized_web_fetch_response(
        json!({
            "url":null,
            "title":"Example",
            "markdown":"Page text",
            "content_complete":true,
            "read_status":"complete",
            "next_offset":null,
            "next_cursor":null,
        }),
        "https://example.com/page".into(),
    );
    assert_eq!(normalized["url"], "https://example.com/page");
    assert!(normalized.get("next_offset").is_none());
    assert!(normalized.get("next_cursor").is_none());
}

#[tokio::test]
async fn web_api_reports_unavailable_and_validates_bounded_inputs() {
    let temp_dir = TempDir::new().unwrap();
    let state = AppState {
        db: Arc::new(Database::open_in_memory().unwrap()),
        transcript_mgr: Arc::new(TranscriptManager::new(temp_dir.path())),
        active_cancellations: Arc::default(),
        child_controls: Default::default(),
        todo_tools: Arc::default(),
        active_steers: Arc::default(),
        active_migrations: Default::default(),
        permission_service: Arc::new(crate::PermissionCoordinator::new()),
        provider: None,
        wirellm_url: None,
        wirellm_key: None,
        models: Default::default(),
        discovered_models: Arc::default(),
        default_model: None,
        max_provider_retries: 10,
        event_bus: Default::default(),
        relay: Default::default(),
        web_provider: Arc::new(crate::web_provider::WebProvider::unavailable_for_tests()),
        antigravity_quota: crate::antigravity_quota::AntigravityQuotaCache::new(),
        opencode_quota: crate::opencode_quota::OpenCodeQuotaCache::new(),
        processes: crate::process_registry::ProcessRegistry::in_memory_for_tests(),
        terminals: std::sync::Arc::new(crate::terminals::TerminalRegistry::in_memory_for_tests()),
    };
    let router = build_router(state);

    let req = axum::http::Request::builder()
        .method(Method::GET)
        .uri("/api/web/status")
        .body(axum::body::Body::empty())
        .unwrap();
    let res = router.clone().oneshot(req).await.unwrap();
    assert_eq!(res.status(), StatusCode::OK);

    let req = axum::http::Request::builder()
        .method(Method::POST)
        .uri("/api/web/search")
        .header("content-type", "application/json")
        .body(axum::body::Body::from(r#"{"query":"   "}"#))
        .unwrap();
    let res = router.clone().oneshot(req).await.unwrap();
    assert_eq!(res.status(), StatusCode::BAD_REQUEST);

    let req = axum::http::Request::builder()
        .method(Method::POST)
        .uri("/api/web/fetch")
        .header("content-type", "application/json")
        .body(axum::body::Body::from(r#"{"url":"file:///etc/passwd"}"#))
        .unwrap();
    let res = router.clone().oneshot(req).await.unwrap();
    assert_eq!(res.status(), StatusCode::BAD_REQUEST);

    let req = axum::http::Request::builder()
        .method(Method::POST)
        .uri("/api/web/search")
        .header("content-type", "application/json")
        .body(axum::body::Body::from(r#"{"query":"Go best practices","limit":5}"#))
        .unwrap();
    let res = router.oneshot(req).await.unwrap();
    assert_eq!(res.status(), StatusCode::SERVICE_UNAVAILABLE);
}

#[test]
fn web_provider_is_disabled_for_non_loopback_listeners() {
    assert!(crate::daemon::web_tools_enabled_for_bind_host("127.0.0.1"));
    assert!(crate::daemon::web_tools_enabled_for_bind_host("::1"));
    assert!(!crate::daemon::web_tools_enabled_for_bind_host("0.0.0.0"));
    assert!(!crate::daemon::web_tools_enabled_for_bind_host("192.168.1.20"));
}

#[test]
fn web_tools_enabled_allows_authenticated_non_loopback_listeners() {
    assert!(crate::daemon::web_tools_enabled("127.0.0.1", None));
    assert!(crate::daemon::web_tools_enabled("::1", None));
    assert!(!crate::daemon::web_tools_enabled("0.0.0.0", None));
    assert!(!crate::daemon::web_tools_enabled("0.0.0.0", Some("   ")));
    assert!(crate::daemon::web_tools_enabled("0.0.0.0", Some("secret-token")));
    assert!(crate::daemon::web_tools_enabled(
        "192.168.1.20",
        Some("secret-token")
    ));
}
