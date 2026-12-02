use axum::body::{Body, to_bytes};
use axum::http::{Method, Request, StatusCode, header::CONTENT_TYPE};
use serde_json::{Value, json};
use tower::ServiceExt;

use crate::automation_test_support::{PROJECT, harness};
use crate::routes::build_unprotected_router;

async fn call(
    router: &axum::Router,
    method: Method,
    path: &str,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let request = Request::builder()
        .method(method)
        .uri(path)
        .header(CONTENT_TYPE, "application/json")
        .body(body.map_or_else(Body::empty, |b| Body::from(b.to_string())))
        .unwrap();
    let response = router.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    (status, serde_json::from_slice(&bytes).unwrap_or(Value::Null))
}

#[tokio::test]
async fn settings_roundtrip_validation_and_external_model_rejection() {
    let h = harness();
    let router = build_unprotected_router(h.state.clone(), false);

    let (status, defaults) = call(&router, Method::GET, "/api/memory/settings", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(defaults["enabled"], false);
    assert_eq!(defaults["run_at"], "03:00");

    // External CLI engine models must be rejected with 400.
    for ext in [
        "claude-code/claude-sonnet-4",
        "antigravity/gemini-4-hydrogen-medium",
        "codex/gpt-6-luna",
    ] {
        let (status, err) = call(
            &router,
            Method::PUT,
            "/api/memory/settings",
            Some(json!({
                "enabled": true,
                "model": ext,
                "run_at": "04:30",
                "min_idle_minutes": 30,
                "max_sessions_per_run": 25,
                "expose_to_agents": true
            })),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{ext}: {err}");
        assert_eq!(err["error"], "invalid_input");
    }

    // Invalid run_at rejected.
    let (status, _) = call(
        &router,
        Method::PUT,
        "/api/memory/settings",
        Some(json!({ "enabled": false, "run_at": "25:99" })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    // Enabled without model rejected.
    let (status, _) = call(
        &router,
        Method::PUT,
        "/api/memory/settings",
        Some(json!({ "enabled": true, "model": null, "run_at": "03:00" })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    // Valid direct provider model persists and roundtrips.
    let (status, saved) = call(
        &router,
        Method::PUT,
        "/api/memory/settings",
        Some(json!({
            "enabled": true,
            "model": "anthropic/claude-sonnet-4",
            "run_at": "04:15",
            "min_idle_minutes": 45,
            "max_sessions_per_run": 20,
            "expose_to_agents": false
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    assert_eq!(saved["enabled"], true);
    assert_eq!(saved["model"], "anthropic/claude-sonnet-4");
    assert_eq!(saved["run_at"], "04:15");
    assert_eq!(saved["expose_to_agents"], false);

    let (status, loaded) = call(&router, Method::GET, "/api/memory/settings", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(loaded, saved);
}

#[tokio::test]
async fn reflect_returns_400_without_model_and_lists_runs() {
    let h = harness();
    let router = build_unprotected_router(h.state.clone(), false);

    let (status, err) = call(&router, Method::POST, "/api/memory/reflect", None).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{err}");
    assert_eq!(err["error"], "invalid_input");

    let (status, runs) = call(&router, Method::GET, "/api/memory/runs?limit=10", None).await;
    assert_eq!(status, StatusCode::OK);
    assert!(runs["runs"].as_array().unwrap().is_empty());
}

#[tokio::test]
async fn memories_crud_filter_and_search() {
    let h = harness();
    let router = build_unprotected_router(h.state.clone(), false);

    // Create global user memory
    let (status, created_global) = call(
        &router,
        Method::POST,
        "/api/memories",
        Some(json!({
            "scope": "global",
            "kind": "user_preference",
            "content": "Prefer concise Rust functions with shallow nesting"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{created_global}");
    assert_eq!(created_global["source"], "user");
    assert_eq!(created_global["status"], "active");
    assert_eq!(created_global["confidence"], 1.0);
    let global_id = created_global["id"].as_str().unwrap().to_string();

    // Create project memory
    let (status, created_proj) = call(
        &router,
        Method::POST,
        "/api/memories",
        Some(json!({
            "scope": "project",
            "project_id": PROJECT,
            "kind": "tooling",
            "content": "Run cargo clippy with -D warnings before committing"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{created_proj}");
    let proj_id = created_proj["id"].as_str().unwrap().to_string();

    // List all
    let (status, all) = call(&router, Method::GET, "/api/memories", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(all["memories"].as_array().unwrap().len(), 2);

    // Filter by scope
    let (_, only_proj) = call(
        &router,
        Method::GET,
        &format!("/api/memories?scope=project&project_id={PROJECT}"),
        None,
    )
    .await;
    assert_eq!(only_proj["memories"].as_array().unwrap().len(), 1);
    assert_eq!(only_proj["memories"][0]["id"], proj_id);

    // FTS search via q=
    let (status, search) = call(
        &router,
        Method::GET,
        &format!("/api/memories?project_id={PROJECT}&q=clippy"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{search}");
    assert_eq!(search["memories"].as_array().unwrap().len(), 1);
    assert_eq!(search["memories"][0]["id"], proj_id);

    // Patch: pin, update content, reject, unpin
    let (status, pinned) = call(
        &router,
        Method::PATCH,
        &format!("/api/memories/{global_id}"),
        Some(json!({ "status": "pinned", "content": "Always prefer concise Rust functions" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{pinned}");
    assert_eq!(pinned["status"], "pinned");
    assert_eq!(pinned["content"], "Always prefer concise Rust functions");

    let (status, rejected) = call(
        &router,
        Method::PATCH,
        &format!("/api/memories/{global_id}"),
        Some(json!({ "status": "rejected" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(rejected["status"], "rejected");

    let (status, unpinned) = call(
        &router,
        Method::PATCH,
        &format!("/api/memories/{global_id}"),
        Some(json!({ "status": "active" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(unpinned["status"], "active");

    // Delete + 404 on missing
    let (status, _) = call(&router, Method::DELETE, &format!("/api/memories/{global_id}"), None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);

    let (status, missing) = call(
        &router,
        Method::PATCH,
        &format!("/api/memories/{global_id}"),
        Some(json!({ "status": "pinned" })),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(missing["error"], "not_found");
}
