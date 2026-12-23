//! `GET /api/sessions/{id}/mcp` must be side-effect free unless `refresh` is set.

use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode};
use mahcode_core::Session;
use tower::ServiceExt;

use crate::automation_test_support::{PROJECT, harness};
use crate::mcp_client::{McpServerStatus, McpStatusCache, NOT_STARTED};
use crate::routes::build_unprotected_router;

async fn get_statuses(router: &axum::Router, uri: &str) -> Vec<McpServerStatus> {
    let response = router
        .clone()
        .oneshot(Request::builder().uri(uri).body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let bytes = to_bytes(response.into_body(), 1024 * 1024).await.unwrap();
    let mut statuses: Vec<McpServerStatus> = serde_json::from_slice(&bytes).unwrap();
    // Every read starts with the built-in server, configured or not.
    let builtin = statuses.remove(0);
    assert_eq!((builtin.name.as_str(), builtin.source.as_str()), ("local-mahcode", "built in"));
    assert!(builtin.status.starts_with("connected; discovered "), "{}", builtin.status);
    statuses
}

#[tokio::test]
async fn default_read_returns_config_only_statuses_before_any_discovery() {
    let h = harness();
    let session = Session::new("main", PROJECT, None);
    h.state.db.insert_session(&session).unwrap();
    let router = build_unprotected_router(h.state.clone(), false);

    let statuses = get_statuses(&router, &format!("/api/sessions/{}/mcp", session.id)).await;

    assert!(McpStatusCache::global().cached(h.dir.path()).is_none());
    assert!(statuses.iter().all(|s| !s.status.starts_with("connected")));
}

#[tokio::test]
async fn default_and_rate_limited_refresh_reads_serve_the_turn_cache() {
    let h = harness();
    let session = Session::new("main", PROJECT, None);
    h.state.db.insert_session(&session).unwrap();
    let router = build_unprotected_router(h.state.clone(), false);
    let recorded = vec![McpServerStatus {
        name: "browser".into(),
        source: "claude global".into(),
        status: NOT_STARTED.into(),
    }];
    McpStatusCache::global().record(h.dir.path(), &recorded);

    let uri = format!("/api/sessions/{}/mcp", session.id);
    assert_eq!(get_statuses(&router, &uri).await, recorded);
    // Inside the refresh window the explicit refresh is answered from cache.
    assert_eq!(
        get_statuses(&router, &format!("{uri}?refresh=1")).await,
        recorded
    );
}

#[tokio::test]
async fn auto_read_serves_a_fresh_cache_without_discovering() {
    let h = harness();
    let session = Session::new("main", PROJECT, None);
    h.state.db.insert_session(&session).unwrap();
    let router = build_unprotected_router(h.state.clone(), false);
    let recorded = vec![McpServerStatus {
        name: "browser".into(),
        source: "claude global".into(),
        status: "connected; discovered 2 tools".into(),
    }];
    McpStatusCache::global().record(h.dir.path(), &recorded);

    let uri = format!("/api/sessions/{}/mcp?auto=1", session.id);
    assert_eq!(get_statuses(&router, &uri).await, recorded);
}

#[tokio::test]
async fn subagent_sessions_show_no_built_in_server_without_a_configured_entry() {
    let h = harness();
    let parent = Session::new("main", PROJECT, None);
    h.state.db.insert_session(&parent).unwrap();
    let child = Session::new("main", PROJECT, Some(parent.id));
    h.state.db.insert_session(&child).unwrap();
    let router = build_unprotected_router(h.state.clone(), false);
    let response = router
        .oneshot(Request::builder().uri(format!("/api/sessions/{}/mcp", child.id)).body(Body::empty()).unwrap())
        .await
        .unwrap();
    let bytes = to_bytes(response.into_body(), 1024 * 1024).await.unwrap();
    let statuses: Vec<McpServerStatus> = serde_json::from_slice(&bytes).unwrap();
    assert!(statuses.iter().all(|s| s.name != "local-mahcode"));
}
