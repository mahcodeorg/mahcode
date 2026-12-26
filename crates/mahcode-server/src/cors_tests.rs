//! Tests for the cross-origin allowlist and WebSocket bearer transports.

use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::http::{
    Request, StatusCode,
    header::{
        ACCESS_CONTROL_ALLOW_HEADERS, ACCESS_CONTROL_ALLOW_METHODS, ACCESS_CONTROL_ALLOW_ORIGIN,
        ACCESS_CONTROL_MAX_AGE, AUTHORIZATION, HOST, ORIGIN, VARY,
    },
};
use tempfile::TempDir;
use tokio::net::TcpListener;
use tokio_tungstenite::connect_async;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tower::ServiceExt;

use crate::cors::{AllowedOrigins, MAC_APP_ORIGIN};
use crate::routes::{AppState, build_router_with_cors};
use crate::{Database, TranscriptManager};

const ALLOWLIST: &str = "https://localhost, capacitor://localhost/,http://localhost:5173";
const TOKEN: &str = "cors-test-token";

fn state() -> AppState {
    let directory = TempDir::new().unwrap();
    AppState {
        db: Arc::new(Database::open_in_memory().unwrap()),
        transcript_mgr: Arc::new(TranscriptManager::new(directory.path())),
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
        max_provider_retries: 0,
        event_bus: Default::default(),
        relay: Default::default(),
        web_provider: Arc::new(crate::web_provider::WebProvider::unavailable_for_tests()),
        antigravity_quota: crate::antigravity_quota::AntigravityQuotaCache::new(),
        opencode_quota: crate::opencode_quota::OpenCodeQuotaCache::new(),
        processes: crate::process_registry::ProcessRegistry::in_memory_for_tests(),
        terminals: std::sync::Arc::new(crate::terminals::TerminalRegistry::in_memory_for_tests()),
    }
}

fn router(token: Option<&str>, allowlist: &str) -> Router {
    build_router_with_cors(
        state(),
        token.map(str::to_owned),
        false,
        AllowedOrigins::parse(allowlist),
    )
}

async fn send(
    router: &Router,
    method: &str,
    uri: &str,
    origin: &str,
    bearer: Option<&str>,
) -> axum::response::Response {
    let mut request = Request::builder()
        .method(method)
        .uri(uri)
        .header(HOST, "127.0.0.1:4040")
        .header(ORIGIN, origin);
    if let Some(bearer) = bearer {
        request = request.header(AUTHORIZATION, format!("Bearer {bearer}"));
    }
    router
        .clone()
        .oneshot(request.body(Body::empty()).unwrap())
        .await
        .unwrap()
}

fn allow_origin(response: &axum::response::Response) -> Option<&str> {
    response
        .headers()
        .get(ACCESS_CONTROL_ALLOW_ORIGIN)
        .map(|value| value.to_str().unwrap())
}

#[test]
fn allowlist_parses_exact_origins_and_gates_wildcard_on_token() {
    let origins = AllowedOrigins::parse(ALLOWLIST);
    assert!(origins.allows("capacitor://localhost", false));
    assert!(origins.allows("http://localhost:5173", false));
    assert!(!origins.allows("http://localhost:5174", true));
    assert!(!origins.allows("null", true));
    assert!(AllowedOrigins::parse(" , ").is_empty());
    let wildcard = AllowedOrigins::parse("*");
    assert!(!wildcard.allows("https://example.test", false));
    assert!(wildcard.allows("https://example.test", true));
}

#[tokio::test]
async fn preflight_from_allowlisted_origin_is_answered_without_credentials() {
    let router = router(Some(TOKEN), ALLOWLIST);
    let response = send(
        &router,
        "OPTIONS",
        "/api/v1/sessions",
        "capacitor://localhost",
        None,
    )
    .await;
    assert_eq!(response.status(), StatusCode::NO_CONTENT);
    let headers = response.headers();
    assert_eq!(allow_origin(&response), Some("capacitor://localhost"));
    assert_eq!(headers.get(VARY).unwrap(), "Origin");
    assert_eq!(
        headers.get(ACCESS_CONTROL_ALLOW_METHODS).unwrap(),
        "GET, POST, PUT, PATCH, DELETE, OPTIONS"
    );
    assert_eq!(
        headers.get(ACCESS_CONTROL_ALLOW_HEADERS).unwrap(),
        "authorization, content-type"
    );
    assert_eq!(headers.get(ACCESS_CONTROL_MAX_AGE).unwrap(), "600");
}

#[tokio::test]
async fn preflight_from_unlisted_origin_gets_no_cors_headers() {
    let router = router(Some(TOKEN), ALLOWLIST);
    let response = send(
        &router,
        "OPTIONS",
        "/api/sessions",
        "http://attacker.invalid",
        None,
    )
    .await;
    assert_ne!(response.status(), StatusCode::NO_CONTENT);
    assert!(allow_origin(&response).is_none());
}

#[tokio::test]
async fn unlisted_cross_origin_unsafe_request_is_still_forbidden() {
    let router = router(Some(TOKEN), ALLOWLIST);
    let response = send(
        &router,
        "POST",
        "/api/sessions/11111111-1111-1111-1111-111111111111/cancel",
        "http://attacker.invalid",
        None,
    )
    .await;
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
    assert!(allow_origin(&response).is_none());
    let websocket = send(&router, "GET", "/api/ws", "http://attacker.invalid", None).await;
    assert_eq!(websocket.status(), StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn allowlisted_origin_without_configured_token_works_on_loopback() {
    let router = router(None, ALLOWLIST);
    let listing = send(
        &router,
        "GET",
        "/api/sessions",
        "http://localhost:5173",
        None,
    )
    .await;
    assert_eq!(listing.status(), StatusCode::OK);
    assert_eq!(allow_origin(&listing), Some("http://localhost:5173"));
    assert_eq!(listing.headers().get(VARY).unwrap(), "Origin");
    let cancel = send(
        &router,
        "POST",
        "/api/sessions/11111111-1111-1111-1111-111111111111/cancel",
        "capacitor://localhost",
        None,
    )
    .await;
    assert_ne!(cancel.status(), StatusCode::FORBIDDEN);
    assert_eq!(allow_origin(&cancel), Some("capacitor://localhost"));
}

#[tokio::test]
async fn allowlisted_origin_requires_token_on_every_api_route_when_configured() {
    let router = router(Some(TOKEN), ALLOWLIST);
    let missing = send(&router, "GET", "/api/health", "https://localhost", None).await;
    assert_eq!(missing.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(allow_origin(&missing), Some("https://localhost"));
    let wrong = send(
        &router,
        "GET",
        "/api/sessions",
        "https://localhost",
        Some("nope"),
    )
    .await;
    assert_eq!(wrong.status(), StatusCode::UNAUTHORIZED);
    let ok = send(
        &router,
        "GET",
        "/api/sessions",
        "https://localhost",
        Some(TOKEN),
    )
    .await;
    assert_eq!(ok.status(), StatusCode::OK);
    assert_eq!(allow_origin(&ok), Some("https://localhost"));
}

#[tokio::test]
async fn wildcard_is_ignored_without_a_token() {
    let open = router(None, "*");
    let response = send(
        &open,
        "OPTIONS",
        "/api/sessions",
        "https://example.test",
        None,
    )
    .await;
    assert!(allow_origin(&response).is_none());
    let ws = send(&open, "GET", "/api/ws", "https://example.test", None).await;
    assert_eq!(ws.status(), StatusCode::FORBIDDEN);

    let guarded = router(Some(TOKEN), "*");
    let response = send(
        &guarded,
        "GET",
        "/api/sessions",
        "https://example.test",
        Some(TOKEN),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(allow_origin(&response), Some("https://example.test"));
}

async fn serve(router: Router) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    format!("ws://{addr}/api/ws")
}

fn ws_request(
    url: &str,
    protocols: Option<&str>,
) -> tokio_tungstenite::tungstenite::handshake::client::Request {
    let mut request = url.into_client_request().unwrap();
    let headers = request.headers_mut();
    headers.insert("origin", "capacitor://localhost".parse().unwrap());
    if let Some(protocols) = protocols {
        headers.insert("sec-websocket-protocol", protocols.parse().unwrap());
    }
    request
}

#[tokio::test]
async fn websocket_accepts_bearer_subprotocol_and_echoes_mahcode_v1() {
    let url = serve(router(Some(TOKEN), ALLOWLIST)).await;
    let protocols = format!("mahcode.v1, mahcode.bearer.{TOKEN}");
    let (_socket, response) = connect_async(ws_request(&url, Some(&protocols)))
        .await
        .expect("subprotocol-authenticated WebSocket connects");
    assert_eq!(response.status(), 101);
    assert_eq!(
        response.headers().get("sec-websocket-protocol").unwrap(),
        "mahcode.v1"
    );
}

#[tokio::test]
async fn websocket_rejects_wrong_bearer_subprotocol() {
    let url = serve(router(Some(TOKEN), ALLOWLIST)).await;
    let request = ws_request(&url, Some("mahcode.v1, mahcode.bearer.wrong"));
    match connect_async(request).await.unwrap_err() {
        tokio_tungstenite::tungstenite::Error::Http(response) => {
            assert_eq!(response.status(), 401);
        }
        error => panic!("expected HTTP rejection, got {error}"),
    }
}

#[tokio::test]
async fn websocket_rejects_access_token_query_parameter() {
    // Query-string tokens leak into proxy/ingress logs and are not accepted.
    let url = serve(router(Some(TOKEN), ALLOWLIST)).await;
    match connect_async(ws_request(&format!("{url}?access_token={TOKEN}"), None))
        .await
        .unwrap_err()
    {
        tokio_tungstenite::tungstenite::Error::Http(response) => {
            assert_eq!(response.status(), 401);
        }
        error => panic!("expected HTTP rejection, got {error}"),
    }
}


#[test]
fn custom_scheme_origin_of_the_mac_app_can_be_allowlisted() {
    let origins = AllowedOrigins::parse("https://localhost,mahcode-app://app");
    assert!(origins.allows(MAC_APP_ORIGIN, false));
    assert!(origins.allows("MAHCODE-APP://APP/", true));
    assert!(!origins.allows("mahcode-app://evil", true));
    assert!(!AllowedOrigins::parse(ALLOWLIST).allows(MAC_APP_ORIGIN, true));
}

#[tokio::test]
async fn mac_app_origin_gets_cors_headers_and_rest_access_with_token() {
    let router = router(Some(TOKEN), "https://localhost,mahcode-app://app");
    let preflight = send(&router, "OPTIONS", "/api/sessions", MAC_APP_ORIGIN, None).await;
    assert_eq!(preflight.status(), StatusCode::NO_CONTENT);
    assert_eq!(allow_origin(&preflight), Some(MAC_APP_ORIGIN));
    let listing = send(&router, "GET", "/api/sessions", MAC_APP_ORIGIN, Some(TOKEN)).await;
    assert_eq!(listing.status(), StatusCode::OK);
    assert_eq!(allow_origin(&listing), Some(MAC_APP_ORIGIN));
}

#[tokio::test]
async fn mac_app_origin_is_forbidden_unless_allowlisted() {
    let router = router(None, ALLOWLIST);
    let ws = send(&router, "GET", "/api/ws", MAC_APP_ORIGIN, None).await;
    assert_eq!(ws.status(), StatusCode::FORBIDDEN);
    let preflight = send(&router, "OPTIONS", "/api/sessions", MAC_APP_ORIGIN, None).await;
    assert!(allow_origin(&preflight).is_none());
}

#[tokio::test]
async fn websocket_upgrade_from_allowlisted_mac_app_origin_is_accepted() {
    let url = serve(router(Some(TOKEN), "mahcode-app://app")).await;
    let mut request = url.into_client_request().unwrap();
    let headers = request.headers_mut();
    headers.insert("origin", MAC_APP_ORIGIN.parse().unwrap());
    headers.insert(
        "sec-websocket-protocol",
        format!("mahcode.v1, mahcode.bearer.{TOKEN}").parse().unwrap(),
    );
    let (_socket, response) = connect_async(request)
        .await
        .expect("allowlisted custom-scheme origin upgrades");
    assert_eq!(response.status(), 101);
}

#[tokio::test]
async fn mac_app_is_allowed_by_default_and_nothing_else_is() {
    let origins = AllowedOrigins::default().with_mac_app();
    for other in [
        "https://localhost",
        "capacitor://localhost",
        "mahcode-app://evil",
        "mahcode-app://app.example",
        "http://app",
        "null",
        "*",
        "https://example.test",
    ] {
        assert!(!origins.allows(other, true), "{other}");
    }
    let open = build_router_with_cors(state(), None, false, origins.clone());
    let health = send(&open, "GET", "/api/health", MAC_APP_ORIGIN, None).await;
    assert_eq!(health.status(), StatusCode::OK);
    assert_eq!(allow_origin(&health), Some(MAC_APP_ORIGIN));
    let other = send(&open, "GET", "/api/health", "https://localhost", None).await;
    assert!(allow_origin(&other).is_none());
    let ws = send(&open, "GET", "/api/ws", "capacitor://localhost", None).await;
    assert_eq!(ws.status(), StatusCode::FORBIDDEN);

    // A configured token is required from it, as from any allowlisted origin.
    let guarded = build_router_with_cors(state(), Some(TOKEN.into()), false, origins);
    let missing = send(&guarded, "GET", "/api/health", MAC_APP_ORIGIN, None).await;
    assert_eq!(missing.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(allow_origin(&missing), Some(MAC_APP_ORIGIN));
}

#[tokio::test]
async fn websocket_from_the_mac_app_upgrades_by_default() {
    let origins = AllowedOrigins::default().with_mac_app();
    let url = serve(build_router_with_cors(state(), None, false, origins)).await;
    let mut request = url.into_client_request().unwrap();
    request
        .headers_mut()
        .insert("origin", MAC_APP_ORIGIN.parse().unwrap());
    let (_socket, response) = connect_async(request).await.expect("upgrades");
    assert_eq!(response.status(), 101);
}
