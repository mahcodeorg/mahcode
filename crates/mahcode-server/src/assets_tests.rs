//! Unit tests for [`crate::assets::static_handler`] and its registration as
//! the fallback on [`crate::routes::build_router`].

use std::sync::Arc;

use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode, Uri};
use tempfile::TempDir;
use tower::ServiceExt;

use super::assets::static_handler;
use super::routes::{AppState, build_router};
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

async fn body_text(response: axum::response::Response) -> String {
    let bytes = to_bytes(response.into_body(), usize::MAX)
        .await
        .expect("response body is readable");
    String::from_utf8_lossy(&bytes).into_owned()
}

#[tokio::test]
async fn root_returns_not_found() {
    let response = static_handler("/".parse::<Uri>().expect("valid URI")).await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    let text = body_text(response).await;
    assert_eq!(text, "not found");
}

#[tokio::test]
async fn arbitrary_non_api_routes_return_not_found() {
    for path in ["/sessions/abc-123", "/dashboard", "/index.html"] {
        let response = static_handler(path.parse::<Uri>().expect("valid URI")).await;
        assert_eq!(
            response.status(),
            StatusCode::NOT_FOUND,
            "path {path} returns 404 Not Found"
        );
    }
}

#[tokio::test]
async fn router_returns_not_found_for_non_api_routes() {
    let (state, _temp_dir) = app_state();
    let router = build_router(state);

    for uri in ["/", "/sessions/abc-123"] {
        let request = Request::builder()
            .uri(uri)
            .body(Body::empty())
            .expect("valid request");
        let response = router
            .clone()
            .oneshot(request)
            .await
            .expect("router is live");
        assert_eq!(
            response.status(),
            StatusCode::NOT_FOUND,
            "{uri} returns 404 Not Found through the router"
        );
    }
}
