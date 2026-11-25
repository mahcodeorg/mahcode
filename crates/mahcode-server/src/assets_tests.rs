//! Unit tests for [`crate::assets`]: the embedded Web UI fallback handler,
//! its helpers, and its registration on the router.
//!
//! The tests must pass whether or not `frontend/dist` was built before
//! compiling, so assertions about served content branch on
//! [`web_ui_available`] and header policy is checked via the helpers.

use std::sync::Arc;

use axum::body::{Body, to_bytes};
use axum::http::header::{CACHE_CONTROL, CONTENT_TYPE};
use axum::http::{Method, Request, StatusCode, Uri};
use axum::response::Response;
use tempfile::TempDir;
use tower::ServiceExt;

use super::assets::{
    CACHE_IMMUTABLE, CACHE_REVALIDATE, FrontendAssets, MISSING_BUNDLE_HTML, cache_control,
    content_type, sanitize_path, static_handler, web_ui_available,
};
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
    static_handler(Method::GET, path.parse::<Uri>().expect("valid URI")).await
}

fn header(response: &Response, name: axum::http::HeaderName) -> Option<&str> {
    response
        .headers()
        .get(name)
        .and_then(|value| value.to_str().ok())
}

async fn body_text(response: Response) -> String {
    let bytes = to_bytes(response.into_body(), usize::MAX)
        .await
        .expect("response body is readable");
    String::from_utf8_lossy(&bytes).into_owned()
}

/// Assert the response is the SPA shell: embedded `index.html` when a bundle
/// exists, the built-in status page otherwise.
async fn assert_html_shell(response: Response, path: &str) {
    assert_eq!(response.status(), StatusCode::OK, "{path} returns 200");
    assert_eq!(
        header(&response, CONTENT_TYPE),
        Some("text/html; charset=utf-8"),
        "{path} is HTML"
    );
    assert_eq!(header(&response, CACHE_CONTROL), Some(CACHE_REVALIDATE));
    let text = body_text(response).await;
    if web_ui_available() {
        assert!(text.contains("id=\"root\""), "{path} serves index.html");
    } else {
        assert_eq!(text, MISSING_BUNDLE_HTML, "{path} serves the status page");
    }
}

#[tokio::test]
async fn root_serves_html_shell() {
    assert_html_shell(get("/").await, "/").await;
}

#[tokio::test]
async fn client_routes_fall_back_to_html_shell() {
    for path in ["/sessions/abc-123", "/dashboard", "/projects/demo/settings"] {
        assert_html_shell(get(path).await, path).await;
    }
}

#[test]
fn status_page_explains_how_to_build() {
    assert!(MISSING_BUNDLE_HTML.contains("Web UI bundle is not built"));
    assert!(MISSING_BUNDLE_HTML.contains("npm ci &amp;&amp; npm run build"));
}

#[tokio::test]
async fn unknown_api_paths_return_not_found() {
    for path in ["/api", "/api/", "/api/nope", "/api/v1/unknown/route"] {
        assert_eq!(get(path).await.status(), StatusCode::NOT_FOUND, "{path}");
    }
}

#[tokio::test]
async fn missing_files_return_not_found_instead_of_index() {
    for path in ["/assets/does-not-exist-123.js", "/missing.png"] {
        assert_eq!(get(path).await.status(), StatusCode::NOT_FOUND, "{path}");
    }
}

#[tokio::test]
async fn traversal_attempts_are_rejected() {
    for path in [
        "/../Cargo.toml",
        "/assets/../../Cargo.toml",
        "/%2e%2e/Cargo.toml",
        "/assets/%2E%2E%2fsecret",
        "/assets/..%5c..%5cCargo.toml",
        "/./index.html",
    ] {
        let response = get(path).await;
        assert_eq!(response.status(), StatusCode::NOT_FOUND, "{path}");
    }
}

#[tokio::test]
async fn unsafe_methods_are_not_allowed() {
    let response = static_handler(Method::POST, "/".parse().expect("valid URI")).await;
    assert_eq!(response.status(), StatusCode::METHOD_NOT_ALLOWED);
}

#[test]
fn sanitize_path_strips_leading_slash_and_rejects_tricks() {
    assert_eq!(sanitize_path("/"), Some(""));
    assert_eq!(sanitize_path("/assets/app.js"), Some("assets/app.js"));
    assert_eq!(sanitize_path("/a/../b"), None);
    assert_eq!(sanitize_path("/a\\b"), None);
    assert_eq!(sanitize_path("/a%2Fb"), None);
    assert_eq!(sanitize_path("/a%00"), None);
}

#[test]
fn content_type_maps_extensions() {
    let cases = [
        ("index.html", "text/html; charset=utf-8"),
        ("assets/app-1a2b.js", "text/javascript; charset=utf-8"),
        ("assets/app-1a2b.css", "text/css; charset=utf-8"),
        ("logo.svg", "image/svg+xml"),
        ("icon.png", "image/png"),
        ("favicon.ico", "image/x-icon"),
        ("data.json", "application/json"),
        ("assets/app.js.map", "application/json"),
        ("assets/font.woff2", "font/woff2"),
        ("manifest.webmanifest", "application/manifest+json"),
        ("UPPER.PNG", "image/png"),
        ("LICENSE", "application/octet-stream"),
        ("archive.bin", "application/octet-stream"),
    ];
    for (path, expected) in cases {
        assert_eq!(content_type(path), expected, "{path}");
    }
}

#[test]
fn cache_control_is_immutable_only_for_hashed_assets() {
    assert_eq!(cache_control("assets/index-DFLbOFeH.js"), CACHE_IMMUTABLE);
    assert_eq!(cache_control("assets/index-BarZiWkT.css"), CACHE_IMMUTABLE);
    assert_eq!(cache_control("index.html"), CACHE_REVALIDATE);
    assert_eq!(cache_control("favicon.ico"), CACHE_REVALIDATE);
    assert_eq!(CACHE_IMMUTABLE, "public, max-age=31536000, immutable");
    assert_eq!(CACHE_REVALIDATE, "no-cache");
}

#[tokio::test]
async fn embedded_assets_are_served_with_type_and_cache_headers() {
    // Only meaningful when a bundle was built; trivially passes otherwise.
    let Some(asset) = FrontendAssets::iter().find(|name| name.starts_with("assets/")) else {
        return;
    };
    let response = get(&format!("/{asset}")).await;
    assert_eq!(response.status(), StatusCode::OK, "{asset}");
    assert_eq!(header(&response, CONTENT_TYPE), Some(content_type(&asset)));
    assert_eq!(header(&response, CACHE_CONTROL), Some(CACHE_IMMUTABLE));
    let body = to_bytes(response.into_body(), usize::MAX)
        .await
        .expect("response body is readable");
    assert!(!body.is_empty(), "{asset} has a body");
}

#[tokio::test]
async fn token_protected_router_serves_shell_without_token() {
    let (state, _temp_dir) = app_state();
    // Mirrors a remote (non-loopback) bind: every API route needs the token.
    let router = build_router_with_api_security(state, Some("secret-token".into()), true);

    for uri in ["/", "/sessions/abc-123"] {
        let request = Request::builder()
            .uri(uri)
            .body(Body::empty())
            .expect("valid request");
        let response = router.clone().oneshot(request).await.expect("router is live");
        assert_html_shell(response, uri).await;
    }

    let request = Request::builder()
        .uri("/api/health")
        .body(Body::empty())
        .expect("valid request");
    let response = router.oneshot(request).await.expect("router is live");
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED, "API still protected");
}

#[test]
fn web_ui_switch_parses_off_values_and_defaults_on() {
    use super::assets::web_ui_enabled_from;
    assert!(web_ui_enabled_from(None));
    assert!(web_ui_enabled_from(Some("1")));
    assert!(web_ui_enabled_from(Some("true")));
    for off in ["0", "false", "OFF", " no ", "disabled"] {
        assert!(!web_ui_enabled_from(Some(off)), "{off} disables the Web UI");
    }
}

#[tokio::test]
async fn api_only_router_returns_404_for_every_non_api_path() {
    let (state, _dir) = app_state();
    let router = super::routes::build_unprotected_router(state, false);
    for path in ["/", "/index.html", "/sessions/123", "/assets/app.js", "/favicon.ico"] {
        let request = Request::get(path).body(Body::empty()).unwrap();
        let response = router.clone().oneshot(request).await.expect("router is live");
        assert_eq!(response.status(), StatusCode::NOT_FOUND, "{path}");
        assert_ne!(
            header(&response, CONTENT_TYPE),
            Some("text/html; charset=utf-8"),
            "{path} serves no HTML"
        );
    }
    let health = Request::get("/api/health").body(Body::empty()).unwrap();
    let response = router.oneshot(health).await.expect("router is live");
    assert_eq!(response.status(), StatusCode::OK);
}
