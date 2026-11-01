//! Unit tests for [`crate::assets::static_handler`] and its registration as
//! the SPA fallback on [`crate::routes::build_router`].
//!
//! Tests run in two configurations:
//! - without the `web-ui` feature: every non-API route serves `DEFAULT_HTML`;
//! - with the `web-ui` feature: the embedded bundle is served with extension
//!   based MIME types, and client-router paths fall back to embedded
//!   `index.html`.
//!
//! Lives in a sibling file per the project's mandatory test-separation rule:
//! never at the bottom of `assets.rs`.

use std::sync::Arc;

use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode, Uri, header::CONTENT_TYPE};
use tempfile::TempDir;
use tower::ServiceExt;

use super::assets::static_handler;
use super::routes::{AppState, build_router};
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
        child_controls: Default::default(),
        todo_tools: Arc::default(),
        active_steers: Arc::default(),
        permission_service: Arc::new(crate::PermissionCoordinator::new()),
        provider: None,
        wirellm_url: None,
        wirellm_key: None,
        models: Default::default(),
        discovered_models: Arc::default(),
        default_model: None,
        max_provider_retries: 10,
        event_bus: Default::default(),
        web_provider: Arc::new(crate::web_provider::WebProvider::unavailable_for_tests()),
    };
    (state, temp_dir)
}

/// Consume the response body and return it as a `String`.
async fn body_text(response: axum::response::Response) -> String {
    let bytes = to_bytes(response.into_body(), usize::MAX)
        .await
        .expect("response body is readable");
    String::from_utf8_lossy(&bytes).into_owned()
}

// ---------------------------------------------------------------------------
// Build without `web-ui`: default status page everywhere.
// ---------------------------------------------------------------------------

#[cfg(not(feature = "web-ui"))]
mod without_web_ui {
    use super::*;

    #[tokio::test]
    async fn root_serves_default_status_page() {
        let response = static_handler("/".parse::<Uri>().expect("valid URI")).await;
        assert_eq!(response.status(), StatusCode::OK, "root returns 200 OK");
        assert_eq!(
            response
                .headers()
                .get(CONTENT_TYPE)
                .and_then(|value| value.to_str().ok()),
            Some("text/html; charset=utf-8"),
            "root is served as HTML",
        );
        let text = body_text(response).await;
        assert!(
            text.starts_with("<html>"),
            "body is an HTML document: {text:?}"
        );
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
    async fn client_route_serves_default_status_page() {
        for path in ["/sessions/abc-123", "/dashboard", "/projects/demo/settings"] {
            let response = static_handler(path.parse::<Uri>().expect("valid URI")).await;
            assert_eq!(
                response.status(),
                StatusCode::OK,
                "SPA fallback path {path} returns 200 OK"
            );
            let text = body_text(response).await;
            assert!(
                text.contains("mahcode daemon running"),
                "path {path} serves the default page: {text}"
            );
        }
    }

    #[tokio::test]
    async fn router_serves_non_api_route() {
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
}

// ---------------------------------------------------------------------------
// Build with `web-ui`: embedded bundle served with SPA fallback.
// ---------------------------------------------------------------------------

#[cfg(feature = "web-ui")]
mod with_web_ui {
    use super::*;

    use crate::assets::FrontendAssets;

    #[tokio::test]
    async fn root_serves_embedded_index_html() {
        let response = static_handler("/".parse::<Uri>().expect("valid URI")).await;
        assert_eq!(response.status(), StatusCode::OK, "root returns 200 OK");
        assert_eq!(
            response
                .headers()
                .get(CONTENT_TYPE)
                .and_then(|value| value.to_str().ok()),
            Some("text/html; charset=utf-8"),
            "root is served as HTML",
        );
        let text = body_text(response).await;
        assert!(
            text.contains("<div id=\"root\"></div>"),
            "embedded index.html mounts the React root: {text}"
        );
    }

    #[tokio::test]
    async fn embedded_asset_is_served_with_content_type() {
        // Name a real embedded asset instead of hard-coding a hashed file
        // name that changes every time the frontend is rebuilt.
        let asset = FrontendAssets::iter()
            .find(|name| name.ends_with(".js"))
            .expect("at least one JavaScript asset is embedded");
        let response = static_handler(format!("/{asset}").parse::<Uri>().expect("valid URI")).await;
        assert_eq!(
            response.status(),
            StatusCode::OK,
            "asset {asset} returns 200 OK"
        );
        assert_eq!(
            response
                .headers()
                .get(CONTENT_TYPE)
                .and_then(|value| value.to_str().ok()),
            Some("application/javascript"),
            "asset {asset} is served as JavaScript",
        );
        let body = to_bytes(response.into_body(), usize::MAX)
            .await
            .expect("response body is readable");
        assert!(!body.is_empty(), "asset {asset} has a non-empty body");
    }

    #[tokio::test]
    async fn client_route_falls_back_to_index_html() {
        let response = static_handler("/sessions/123".parse::<Uri>().expect("valid URI")).await;
        assert_eq!(
            response.status(),
            StatusCode::OK,
            "client route /sessions/123 returns 200 OK"
        );
        assert_eq!(
            response
                .headers()
                .get(CONTENT_TYPE)
                .and_then(|value| value.to_str().ok()),
            Some("text/html; charset=utf-8"),
            "client route is served index.html as HTML",
        );
        let text = body_text(response).await;
        assert!(
            text.contains("<div id=\"root\"></div>"),
            "SPA fallback serves embedded index.html: {text}"
        );
    }

    #[tokio::test]
    async fn router_serves_root_and_client_route() {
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

        let request = Request::builder()
            .uri("/sessions/123")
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
            "client route is served through the router rather than 404"
        );
    }
}
