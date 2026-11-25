//! Relay caller tagging and the token-less `/api/v1/relay/*` exception.

use std::collections::BTreeMap;
use std::net::SocketAddr;
use std::sync::Arc;

use axum::body::Body;
use axum::extract::ConnectInfo;
use axum::http::{Method, Request, StatusCode, header::AUTHORIZATION};
use tempfile::TempDir;
use tower::ServiceExt;

use crate::relay_client::RelayHandle;
use crate::routes::{AppState, build_router_with_api_security};
use crate::{Database, TranscriptManager};

fn state(directory: &TempDir, relay: RelayHandle) -> AppState {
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
        models: BTreeMap::new(),
        discovered_models: Arc::default(),
        default_model: None,
        max_provider_retries: 0,
        event_bus: Default::default(),
        relay,
        web_provider: Arc::new(crate::web_provider::WebProvider::unavailable_for_tests()),
        antigravity_quota: crate::antigravity_quota::AntigravityQuotaCache::new(),
        opencode_quota: crate::opencode_quota::OpenCodeQuotaCache::new(),
        processes: crate::process_registry::ProcessRegistry::in_memory_for_tests(),
        terminals: std::sync::Arc::new(crate::terminals::TerminalRegistry::in_memory_for_tests()),
    }
}

fn request(method: Method, uri: &str, peer: &str, bearer: Option<&str>) -> Request<Body> {
    let mut builder = Request::builder()
        .method(method)
        .uri(uri)
        .header("host", "127.0.0.1:4040");
    if let Some(token) = bearer {
        builder = builder.header(AUTHORIZATION, format!("Bearer {token}"));
    }
    let mut request = builder
        .header("x-mahcode-relay-device", "abcdef0123456789")
        .body(Body::empty())
        .unwrap();
    request
        .extensions_mut()
        .insert(ConnectInfo(peer.parse::<SocketAddr>().unwrap()));
    request
}

#[tokio::test]
async fn internal_token_from_loopback_is_a_relay_caller() {
    let directory = TempDir::new().unwrap();
    let relay = RelayHandle::default();
    let token = relay.internal_token().to_string();
    let router = build_router_with_api_security(state(&directory, relay), None, false);
    let devices = router
        .clone()
        .oneshot(request(
            Method::GET,
            "/api/v1/sessions",
            "127.0.0.1:5000",
            Some(&token),
        ))
        .await
        .unwrap();
    assert_eq!(devices.status(), StatusCode::OK);
    let pairing = router
        .clone()
        .oneshot(request(
            Method::POST,
            "/api/v1/relay/pairings",
            "127.0.0.1:5000",
            Some(&token),
        ))
        .await
        .unwrap();
    assert_eq!(pairing.status(), StatusCode::FORBIDDEN);
    let connect = router
        .oneshot(request(
            Method::POST,
            "/api/v1/relay/disconnect",
            "[::1]:5000",
            Some(&token),
        ))
        .await
        .unwrap();
    assert_eq!(connect.status(), StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn internal_token_from_remote_peer_is_rejected() {
    let directory = TempDir::new().unwrap();
    let relay = RelayHandle::default();
    let token = relay.internal_token().to_string();
    let router = build_router_with_api_security(
        state(&directory, relay),
        Some("a-secure-token".into()),
        true,
    );
    let response = router
        .oneshot(request(
            Method::GET,
            "/api/v1/relay/status",
            "10.0.0.5:5000",
            Some(&token),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn tokenless_loopback_daemon_allows_relay_routes_only() {
    let directory = TempDir::new().unwrap();
    let router =
        build_router_with_api_security(state(&directory, RelayHandle::default()), None, false);
    let status = router
        .clone()
        .oneshot(request(
            Method::GET,
            "/api/v1/relay/status",
            "127.0.0.1:5000",
            None,
        ))
        .await
        .unwrap();
    assert_eq!(status.status(), StatusCode::OK);
    let sessions = router
        .clone()
        .oneshot(request(
            Method::GET,
            "/api/v1/sessions",
            "127.0.0.1:5000",
            None,
        ))
        .await
        .unwrap();
    assert_eq!(sessions.status(), StatusCode::SERVICE_UNAVAILABLE);
    let remote = router
        .clone()
        .oneshot(request(
            Method::GET,
            "/api/v1/relay/status",
            "10.0.0.5:5000",
            None,
        ))
        .await
        .unwrap();
    assert_eq!(remote.status(), StatusCode::SERVICE_UNAVAILABLE);
    let mut rebinding = request(Method::GET, "/api/v1/relay/status", "127.0.0.1:5000", None);
    rebinding
        .headers_mut()
        .insert("host", "attacker.invalid".parse().unwrap());
    let rebinding = router.oneshot(rebinding).await.unwrap();
    assert_eq!(rebinding.status(), StatusCode::SERVICE_UNAVAILABLE);
}

#[tokio::test]
async fn configured_token_still_required_for_local_relay_routes() {
    let directory = TempDir::new().unwrap();
    let router = build_router_with_api_security(
        state(&directory, RelayHandle::default()),
        Some("a-secure-token".into()),
        false,
    );
    let response = router
        .clone()
        .oneshot(request(
            Method::GET,
            "/api/v1/relay/status",
            "127.0.0.1:5000",
            None,
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    let forged = router
        .oneshot(request(
            Method::GET,
            "/api/v1/relay/devices",
            "127.0.0.1:5000",
            Some("a-secure-token"),
        ))
        .await
        .unwrap();
    // Authenticated locally; the forged device header is stripped, so no relay caller.
    assert_eq!(forged.status(), StatusCode::CONFLICT);
}
