//! Tests for security headers, failed-auth throttling, and WebSocket
//! authentication on protected binds.

use std::net::SocketAddr;
use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::extract::ConnectInfo;
use axum::http::header::{
    AUTHORIZATION, CONTENT_SECURITY_POLICY, REFERRER_POLICY, RETRY_AFTER,
    STRICT_TRANSPORT_SECURITY, X_CONTENT_TYPE_OPTIONS, X_FRAME_OPTIONS,
};
use axum::http::{Request, StatusCode};
use axum::response::Response;
use tempfile::TempDir;
use tokio::net::TcpListener;
use tokio_tungstenite::connect_async;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tower::ServiceExt;

use crate::client_ip::TrustedProxies;
use crate::routes::{AppState, build_router_with_proxies};
use crate::security_headers::{BASE_CSP, HSTS, HTML_CSP};
use crate::{Database, TranscriptManager};

const TOKEN: &str = "security-test-token-security-test-token";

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

fn protected_router() -> Router {
    build_router_with_proxies(
        state(),
        Some(TOKEN.into()),
        true,
        Default::default(),
        TrustedProxies::default(),
    )
}

async fn get(router: &Router, path: &str, peer: &str, headers: &[(&str, &str)]) -> Response {
    let mut builder = Request::builder().uri(path);
    for (name, value) in headers {
        builder = builder.header(*name, *value);
    }
    let mut request = builder.body(Body::empty()).unwrap();
    let peer: SocketAddr = peer.parse().unwrap();
    request.extensions_mut().insert(ConnectInfo(peer));
    router.clone().oneshot(request).await.unwrap()
}

fn header<'a>(response: &'a Response, name: &axum::http::HeaderName) -> Option<&'a str> {
    response
        .headers()
        .get(name)
        .map(|value| value.to_str().unwrap())
}

fn assert_baseline_headers(response: &Response) {
    assert_eq!(header(response, &X_CONTENT_TYPE_OPTIONS), Some("nosniff"));
    assert_eq!(header(response, &REFERRER_POLICY), Some("no-referrer"));
    assert_eq!(header(response, &X_FRAME_OPTIONS), Some("DENY"));
}

#[tokio::test]
async fn api_and_error_responses_carry_security_headers() {
    let router = protected_router();
    let bearer = format!("Bearer {TOKEN}");
    let ok = get(
        &router,
        "/api/health",
        "8.8.8.8:1",
        &[("authorization", &bearer)],
    )
    .await;
    assert_eq!(ok.status(), StatusCode::OK);
    assert_baseline_headers(&ok);
    assert_eq!(header(&ok, &CONTENT_SECURITY_POLICY), Some(BASE_CSP));
    assert_eq!(header(&ok, &STRICT_TRANSPORT_SECURITY), None);

    let denied = get(&router, "/api/health", "8.8.8.8:1", &[]).await;
    assert_eq!(denied.status(), StatusCode::UNAUTHORIZED);
    assert_baseline_headers(&denied);
}

#[tokio::test]
async fn html_pages_get_the_full_content_security_policy() {
    let router = protected_router();
    for path in ["/", "/index.html", "/sessions/123"] {
        let response = get(&router, path, "8.8.8.8:1", &[]).await;
        assert_eq!(response.status(), StatusCode::OK, "{path}");
        assert_baseline_headers(&response);
        assert_eq!(header(&response, &CONTENT_SECURITY_POLICY), Some(HTML_CSP));
    }
}

#[tokio::test]
async fn hsts_only_for_https_via_trusted_proxy() {
    let router = protected_router();
    let https = [("x-forwarded-proto", "https")];
    let via_proxy = get(&router, "/", "10.0.0.5:1", &https).await;
    assert_eq!(header(&via_proxy, &STRICT_TRANSPORT_SECURITY), Some(HSTS));
    let spoofed = get(&router, "/", "8.8.8.8:1", &https).await;
    assert_eq!(header(&spoofed, &STRICT_TRANSPORT_SECURITY), None);
    let plain = get(&router, "/", "10.0.0.5:1", &[("x-forwarded-proto", "http")]).await;
    assert_eq!(header(&plain, &STRICT_TRANSPORT_SECURITY), None);
}

#[tokio::test]
async fn repeated_auth_failures_are_throttled_per_client() {
    let router = protected_router();
    let wrong = [("authorization", "Bearer wrong")];
    for _ in 0..10 {
        let response = get(&router, "/api/sessions", "203.0.113.1:1", &wrong).await;
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    }
    let blocked = get(&router, "/api/sessions", "203.0.113.1:2", &wrong).await;
    assert_eq!(blocked.status(), StatusCode::TOO_MANY_REQUESTS);
    let retry: u64 = header(&blocked, &RETRY_AFTER).unwrap().parse().unwrap();
    assert!((290..=300).contains(&retry), "{retry}");
    assert_baseline_headers(&blocked);

    // Even the right token is refused while the block lasts.
    let bearer = format!("Bearer {TOKEN}");
    let good = [("authorization", bearer.as_str())];
    let still_blocked = get(&router, "/api/sessions", "203.0.113.1:3", &good).await;
    assert_eq!(still_blocked.status(), StatusCode::TOO_MANY_REQUESTS);

    // Other clients are unaffected, and unprotected static files still load.
    let other = get(&router, "/api/sessions", "203.0.113.2:1", &good).await;
    assert_eq!(other.status(), StatusCode::OK);
    let page = get(&router, "/", "203.0.113.1:4", &[]).await;
    assert_eq!(page.status(), StatusCode::OK);
}

#[tokio::test]
async fn throttling_uses_forwarded_client_only_behind_trusted_proxy() {
    let router = protected_router();
    let wrong_from = |client: &'static str| {
        [
            ("authorization", "Bearer wrong"),
            ("x-forwarded-for", client),
        ]
    };
    for _ in 0..10 {
        get(
            &router,
            "/api/sessions",
            "10.0.0.5:1",
            &wrong_from("198.51.100.7"),
        )
        .await;
    }
    let blocked = get(
        &router,
        "/api/sessions",
        "10.0.0.5:1",
        &wrong_from("198.51.100.7"),
    )
    .await;
    assert_eq!(blocked.status(), StatusCode::TOO_MANY_REQUESTS);
    // Another client behind the same ingress is not blocked.
    let other = get(
        &router,
        "/api/sessions",
        "10.0.0.5:1",
        &wrong_from("198.51.100.8"),
    )
    .await;
    assert_eq!(other.status(), StatusCode::UNAUTHORIZED);

    // An untrusted peer cannot rotate its identity through the header.
    for n in 0..10 {
        let spoof = format!("192.0.2.{n}");
        let headers = [
            ("authorization", "Bearer wrong"),
            ("x-forwarded-for", spoof.as_str()),
        ];
        get(&router, "/api/sessions", "8.8.4.4:1", &headers).await;
    }
    let spoofer = get(
        &router,
        "/api/sessions",
        "8.8.4.4:1",
        &wrong_from("192.0.2.99"),
    )
    .await;
    assert_eq!(spoofer.status(), StatusCode::TOO_MANY_REQUESTS);
}

async fn serve_with_connect_info(router: Router) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(
            listener,
            router.into_make_service_with_connect_info::<SocketAddr>(),
        )
        .await
        .unwrap()
    });
    format!("ws://{addr}/api/ws")
}

#[tokio::test]
async fn unauthenticated_websocket_upgrade_is_rejected_on_protected_bind() {
    let url = serve_with_connect_info(protected_router()).await;
    let request = url.as_str().into_client_request().unwrap();
    match connect_async(request).await.unwrap_err() {
        tokio_tungstenite::tungstenite::Error::Http(response) => {
            assert_eq!(response.status(), 401);
        }
        error => panic!("expected HTTP rejection, got {error}"),
    }

    let mut request = url.as_str().into_client_request().unwrap();
    request
        .headers_mut()
        .insert(AUTHORIZATION, format!("Bearer {TOKEN}").parse().unwrap());
    let (_socket, response) = connect_async(request).await.expect("authorized upgrade");
    assert_eq!(response.status(), 101);
}

#[test]
fn weak_token_warning_threshold() {
    use crate::daemon::weak_token_warning;
    assert!(weak_token_warning("short").is_some());
    assert!(weak_token_warning(&"x".repeat(31)).is_some());
    assert!(weak_token_warning(&"x".repeat(32)).is_none());
    let warning = weak_token_warning("abc").unwrap();
    assert!(!warning.contains("abc"), "warning must not echo the token");
}

#[test]
fn websocket_message_cap_is_bounded() {
    assert_eq!(crate::ws::MAX_WS_MESSAGE_BYTES, 8 * 1024 * 1024);
}
