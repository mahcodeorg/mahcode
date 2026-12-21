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

#[tokio::test]
async fn scoped_mcp_token_is_restricted_to_loopback_post_api_mcp() {
    use std::net::SocketAddr;
    use axum::extract::ConnectInfo;
    use axum::http::{Method, header::CONTENT_TYPE};
    use mahcode_core::SessionId;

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

    let sid = SessionId::new();
    let scoped = crate::scoped_tokens::issue(
        sid,
        &["permission_prompt"],
        crate::scoped_tokens::DEFAULT_SCOPED_TOKEN_TTL,
    );
    let bearer = format!("Bearer {}", scoped.as_str());
    let mcp_body = r#"{"jsonrpc":"2.0","id":1,"method":"tools/list"}"#;

    // 1. Loopback POST /api/mcp succeeds and is scoped.
    let mut ok_req = Request::builder()
        .method(Method::POST)
        .uri("/api/mcp")
        .header("host", "127.0.0.1:4040")
        .header(AUTHORIZATION, &bearer)
        .header(CONTENT_TYPE, "application/json")
        .body(Body::from(mcp_body))
        .unwrap();
    ok_req
        .extensions_mut()
        .insert(ConnectInfo("127.0.0.1:51234".parse::<SocketAddr>().unwrap()));
    let ok_resp = router.clone().oneshot(ok_req).await.unwrap();
    assert_eq!(ok_resp.status(), StatusCode::OK);
    let bytes = axum::body::to_bytes(ok_resp.into_body(), 1024 * 1024)
        .await
        .unwrap();
    let json: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    let tools = json["result"]["tools"].as_array().unwrap();
    assert_eq!(tools.len(), 1);
    assert_eq!(tools[0]["name"], "permission_prompt");

    // 2. Non-loopback POST /api/mcp is rejected.
    let mut remote_req = Request::builder()
        .method(Method::POST)
        .uri("/api/mcp")
        .header("host", "127.0.0.1:4040")
        .header(AUTHORIZATION, &bearer)
        .header(CONTENT_TYPE, "application/json")
        .body(Body::from(mcp_body))
        .unwrap();
    remote_req
        .extensions_mut()
        .insert(ConnectInfo("203.0.113.10:51234".parse::<SocketAddr>().unwrap()));
    let remote_resp = router.clone().oneshot(remote_req).await.unwrap();
    assert_eq!(remote_resp.status(), StatusCode::UNAUTHORIZED);

    // 3. Other routes/methods with scoped token are rejected and count toward rate limiting.
    let mut sessions_req = Request::builder()
        .method(Method::GET)
        .uri("/api/v1/sessions")
        .header("host", "127.0.0.1:4040")
        .header(AUTHORIZATION, &bearer)
        .body(Body::empty())
        .unwrap();
    sessions_req
        .extensions_mut()
        .insert(ConnectInfo("127.0.0.1:51234".parse::<SocketAddr>().unwrap()));
    let sessions_resp = router.clone().oneshot(sessions_req).await.unwrap();
    assert_eq!(sessions_resp.status(), StatusCode::UNAUTHORIZED);

    // Repeated failures from a fresh IP trigger the auth throttle (429).
    let mut saw_429 = false;
    for _ in 0..25 {
        let mut req = Request::builder()
            .method(Method::GET)
            .uri("/api/v1/sessions")
            .header("host", "127.0.0.1:4040")
            .header(AUTHORIZATION, &bearer)
            .body(Body::empty())
            .unwrap();
        req.extensions_mut()
            .insert(ConnectInfo("127.0.0.2:51234".parse::<SocketAddr>().unwrap()));
        let resp = router.clone().oneshot(req).await.unwrap();
        if resp.status() == StatusCode::TOO_MANY_REQUESTS {
            saw_429 = true;
            break;
        }
        assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);
    }
    assert!(saw_429, "scoped token on non-MCP route must feed auth throttle");
}
