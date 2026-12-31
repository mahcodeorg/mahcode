//! Tests of [`crate::landing`]: the page on `/`, the refusals around it and its
//! registration on the router.

use std::sync::Arc;

use axum::body::{Body, to_bytes};
use axum::http::header::{CONTENT_SECURITY_POLICY, CONTENT_TYPE};
use axum::http::{Method, Request, StatusCode, Uri};
use axum::response::Response;
use tempfile::TempDir;
use tower::ServiceExt;

use super::landing::{PAGE_HTML, landing_handler};
use super::routes::{AppState, build_router_with_api_security};
use crate::{Database, TranscriptManager};

fn app_state() -> (AppState, TempDir) {
    let db = Arc::new(Database::open_in_memory().expect("in-memory database opens"));
    let temp_dir = TempDir::new().expect("transcript base directory is created");
    let transcript_mgr = Arc::new(TranscriptManager::new(temp_dir.path()));
    let state = AppState {
        db,
        transcript_mgr,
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
    (state, temp_dir)
}

async fn get(path: &str) -> Response {
    landing_handler(Method::GET, path.parse::<Uri>().expect("valid URI")).await
}

async fn body_text(response: Response) -> String {
    let bytes = to_bytes(response.into_body(), usize::MAX)
        .await
        .expect("response body is readable");
    String::from_utf8_lossy(&bytes).into_owned()
}

#[tokio::test]
async fn root_serves_the_page_with_a_policy_that_allows_no_script() {
    let response = get("/").await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.headers()[CONTENT_TYPE], "text/html; charset=utf-8");
    let policy = response.headers()[CONTENT_SECURITY_POLICY]
        .to_str()
        .expect("ASCII policy");
    assert!(policy.starts_with("default-src 'none';"), "{policy}");
    assert!(!policy.contains("script-src"), "{policy}");
    assert_eq!(body_text(response).await, PAGE_HTML);
}

#[test]
fn page_has_no_script_and_points_to_the_app() {
    assert!(!PAGE_HTML.contains("<script"));
    assert!(PAGE_HTML.contains("get the mahcode app"));
}

#[tokio::test]
async fn every_other_path_is_not_found() {
    for path in [
        "/api",
        "/api/",
        "/api/nope",
        "/api/v1/unknown/route",
        "/index.html",
        "/sessions/abc-123",
        "/assets/app.js",
        "/favicon.ico",
        "/../Cargo.toml",
        "/assets/../../Cargo.toml",
        "/%2e%2e/Cargo.toml",
        "/assets/..%5c..%5cCargo.toml",
        "/./index.html",
    ] {
        assert_eq!(get(path).await.status(), StatusCode::NOT_FOUND, "{path}");
    }
}

#[tokio::test]
async fn unsafe_methods_are_not_allowed() {
    let response = landing_handler(Method::POST, "/".parse().expect("valid URI")).await;
    assert_eq!(response.status(), StatusCode::METHOD_NOT_ALLOWED);
}

#[tokio::test]
async fn token_protected_router_serves_the_page_without_a_token() {
    let (state, _temp_dir) = app_state();
    // Mirrors a remote (non-loopback) bind: every API route needs the token.
    let router = build_router_with_api_security(state, Some("secret-token".into()), true);

    let page = Request::get("/")
        .body(Body::empty())
        .expect("valid request");
    let response = router.clone().oneshot(page).await.expect("router is live");
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(body_text(response).await, PAGE_HTML);

    let health = Request::get("/api/health")
        .body(Body::empty())
        .expect("valid request");
    let response = router.oneshot(health).await.expect("router is live");
    assert_eq!(
        response.status(),
        StatusCode::UNAUTHORIZED,
        "API still protected"
    );
}
