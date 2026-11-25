use std::collections::BTreeMap;
use std::sync::Arc;

use axum::body::Body;
use axum::http::{
    Request, StatusCode,
    header::{ACCESS_CONTROL_ALLOW_ORIGIN, AUTHORIZATION, ORIGIN},
};
use tempfile::TempDir;
use tower::ServiceExt;

use crate::routes::{AppState, build_router_with_api_security};
use crate::{Database, TranscriptManager};

#[tokio::test]
async fn local_versioned_api_is_protected_while_legacy_api_and_static_routes_work() {
    let directory = TempDir::new().unwrap();
    let state = AppState {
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
        relay: Default::default(),
        web_provider: Arc::new(crate::web_provider::WebProvider::unavailable_for_tests()),
        antigravity_quota: crate::antigravity_quota::AntigravityQuotaCache::new(),
        opencode_quota: crate::opencode_quota::OpenCodeQuotaCache::new(),
        processes: crate::process_registry::ProcessRegistry::in_memory_for_tests(),
        terminals: std::sync::Arc::new(crate::terminals::TerminalRegistry::in_memory_for_tests()),
    };
    let router = build_router_with_api_security(state, Some("a-secure-token".into()), false);
    let unauthorized = router
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/sessions")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(unauthorized.status(), StatusCode::UNAUTHORIZED);

    let authorized = router
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/sessions")
                .header(AUTHORIZATION, "Bearer a-secure-token")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(authorized.status(), StatusCode::OK);

    let legacy_health = router
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/health")
                .header(ORIGIN, "http://attacker.invalid")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(legacy_health.status(), StatusCode::OK);
    assert!(
        legacy_health
            .headers()
            .get(ACCESS_CONTROL_ALLOW_ORIGIN)
            .is_none()
    );

    let rebinding_cancel = router
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/sessions/11111111-1111-1111-1111-111111111111/cancel")
                .header("host", "attacker.invalid")
                .header(ORIGIN, "http://attacker.invalid")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(rebinding_cancel.status(), StatusCode::FORBIDDEN);

    let rebinding_websocket = router
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/ws")
                .header("host", "attacker.invalid")
                .header(ORIGIN, "http://attacker.invalid")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(rebinding_websocket.status(), StatusCode::FORBIDDEN);

    let forwarded_scheme_spoof = router
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("http://127.0.0.1/api/sessions/11111111-1111-1111-1111-111111111111/cancel")
                .header("host", "127.0.0.1")
                .header("x-forwarded-proto", "https")
                .header(ORIGIN, "https://127.0.0.1")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(forwarded_scheme_spoof.status(), StatusCode::FORBIDDEN);

    let https_origin_on_loopback_http = router
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/sessions/11111111-1111-1111-1111-111111111111/cancel")
                .header("host", "127.0.0.1")
                .header(ORIGIN, "https://127.0.0.1")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(
        https_origin_on_loopback_http.status(),
        StatusCode::FORBIDDEN
    );

    let static_route = router
        .oneshot(Request::builder().uri("/").body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_ne!(static_route.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn unconfigured_loopback_api_token_disables_only_the_versioned_api() {
    let directory = TempDir::new().unwrap();
    let state = AppState {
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
        relay: Default::default(),
        web_provider: Arc::new(crate::web_provider::WebProvider::unavailable_for_tests()),
        antigravity_quota: crate::antigravity_quota::AntigravityQuotaCache::new(),
        opencode_quota: crate::opencode_quota::OpenCodeQuotaCache::new(),
        processes: crate::process_registry::ProcessRegistry::in_memory_for_tests(),
        terminals: std::sync::Arc::new(crate::terminals::TerminalRegistry::in_memory_for_tests()),
    };
    let router = build_router_with_api_security(state, None, false);
    let protected = router
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/sessions")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(protected.status(), StatusCode::SERVICE_UNAVAILABLE);
    let legacy = router
        .oneshot(
            Request::builder()
                .uri("/api/health")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(legacy.status(), StatusCode::OK);
}

#[tokio::test]
async fn remote_policy_protects_legacy_api_routes_as_well() {
    let directory = TempDir::new().unwrap();
    let state = AppState {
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
        relay: Default::default(),
        web_provider: Arc::new(crate::web_provider::WebProvider::unavailable_for_tests()),
        antigravity_quota: crate::antigravity_quota::AntigravityQuotaCache::new(),
        opencode_quota: crate::opencode_quota::OpenCodeQuotaCache::new(),
        processes: crate::process_registry::ProcessRegistry::in_memory_for_tests(),
        terminals: std::sync::Arc::new(crate::terminals::TerminalRegistry::in_memory_for_tests()),
    };
    let router = build_router_with_api_security(state, Some("remote-token".into()), true);
    let unauthorized = router
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/health")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(unauthorized.status(), StatusCode::UNAUTHORIZED);
    let authorized = router
        .oneshot(
            Request::builder()
                .uri("/api/health")
                .header(AUTHORIZATION, "Bearer remote-token")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(authorized.status(), StatusCode::OK);
}
