//! Unit tests for [`crate::assets::static_handler`] and its registration as
//! the SPA fallback on [`crate::routes::build_router`].
//!
//! Lives in a sibling file per the project's mandatory test-separation rule:
//! never at the bottom of `assets.rs`.

use std::sync::Arc;

use axum::body::{to_bytes, Body};
use axum::http::{header::CONTENT_TYPE, Request, StatusCode, Uri};
use tempfile::TempDir;
use tower::ServiceExt;

use super::assets::static_handler;
use super::routes::{build_router, AppState};
use crate::{Database, TranscriptManager};

/// Build an [`AppState`] backed by an in-memory database and a temporary
/// transcript directory.
fn app_state() -> (AppState, TempDir) {
    let db = Arc::new(Database::open_in_memory().expect("in-memory database opens"));
    let temp_dir = TempDir::new().expect("transcript base directory is created");
    let transcript_mgr = Arc::new(TranscriptManager::new(temp_dir.path()));
    let state = AppState {
        db,
        transcript_mgr,
        active_cancellations: Arc::default(),
        provider: None,
        event_bus: Default::default(),
    };
    (state, temp_dir)
}

#[tokio::test]
async fn static_handler_root_returns_default_status_page() {
    let response = static_handler("/".parse::<Uri>().expect("valid URI")).await;
    assert_eq!(response.status(), StatusCode::OK, "root returns 200 OK");
    assert_eq!(
        response
            .headers()
            .get(CONTENT_TYPE)
            .and_then(|value| value.to_str().ok()),
        Some("text/html; charset=utf-8"),
        "root is served as HTML"
    );
    let body = to_bytes(response.into_body(), usize::MAX)
        .await
        .expect("response body is readable");
    assert!(
        body.starts_with(b"<html>"),
        "body is an HTML document: {body:?}"
    );
    let text = String::from_utf8_lossy(&body);
    assert!(
        text.contains("mahcode daemon running"),
        "body names the daemon: {text}"
    );
    assert!(
        text.contains("Web UI bundle not built yet"),
        "body advertises the missing bundle: {text}"
    );
}

#[tokio::test]
async fn static_handler_spa_fallback_returns_ok() {
    // Client-router paths match no static file and fall back to index.html
    // (or the default page when nothing is embedded).
    for path in ["/sessions/abc-123", "/dashboard", "/projects/demo/settings"] {
        let response = static_handler(path.parse::<Uri>().expect("valid URI")).await;
        assert_eq!(
            response.status(),
            StatusCode::OK,
            "SPA fallback path {path} returns 200 OK"
        );
    }
}

#[tokio::test]
async fn build_router_serves_non_api_route() {
    let (state, _temp_dir) = app_state();
    let router = build_router(state);

    let request = Request::builder()
        .uri("/")
        .body(Body::empty())
        .expect("valid request");
    let response = router
        .clone()
        .oneshot(request)
        .await
        .expect("router is live");
    assert_eq!(
        response.status(),
        StatusCode::OK,
        "root is served through the router"
    );

    // A client-router path is served too, rather than falling through to 404.
    let request = Request::builder()
        .uri("/sessions/abc-123")
        .body(Body::empty())
        .expect("valid request");
    let response = router
        .clone()
        .oneshot(request)
        .await
        .expect("router is live");
    assert_eq!(
        response.status(),
        StatusCode::OK,
        "SPA fallback path is served through the router"
    );
}
