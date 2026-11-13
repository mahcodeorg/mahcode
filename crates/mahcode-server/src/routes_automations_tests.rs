use axum::body::{Body, to_bytes};
use axum::http::{Method, Request, StatusCode, header::CONTENT_TYPE};
use serde_json::{Value, json};
use tower::ServiceExt;

use crate::automation_test_support::{PROJECT, harness};
use crate::routes::build_unprotected_router;

async fn call(router: &axum::Router, method: Method, path: &str, body: Option<Value>) -> (StatusCode, Value) {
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

fn body() -> Value {
    json!({
        "name": "Standup notes",
        "project_id": PROJECT,
        "prompt": "Write standup notes",
        "schedule": {"type": "cron", "expr": "*/30 9-16 * * 1-5", "timezone": "Europe/Helsinki"},
        "session_ttl_seconds": 86400
    })
}

#[tokio::test]
async fn crud_round_trip() {
    let h = harness();
    let router = build_unprotected_router(h.state.clone(), false);
    let (status, created) = call(&router, Method::POST, "/api/automations", Some(body())).await;
    assert_eq!(status, StatusCode::CREATED, "{created}");
    assert_eq!(created["schedule_description"], "Every 30 minutes, 09:00–16:30, Monday to Friday (Europe/Helsinki)");
    assert_eq!(created["session_ttl_seconds"], 86400);
    let id = created["id"].as_str().unwrap().to_string();

    let (status, list) = call(&router, Method::GET, &format!("/api/automations?project_id={PROJECT}"), None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(list["automations"].as_array().unwrap().len(), 1);
    let (_, other) = call(&router, Method::GET, "/api/automations?project_id=other", None).await;
    assert!(other["automations"].as_array().unwrap().is_empty());

    let (status, patched) = call(&router, Method::PATCH, &format!("/api/automations/{id}"), Some(json!({"name": "Renamed", "session_ttl_seconds": null, "enabled": false}))).await;
    assert_eq!(status, StatusCode::OK, "{patched}");
    assert_eq!(patched["name"], "Renamed");
    assert_eq!(patched["session_ttl_seconds"], Value::Null);
    assert_eq!(patched["next_run_at"], Value::Null);
    assert_eq!(patched["prompt"], "Write standup notes");

    let (status, got) = call(&router, Method::GET, &format!("/api/automations/{id}"), None).await;
    assert_eq!((status, got["name"].clone()), (StatusCode::OK, json!("Renamed")));

    let (status, run) = call(&router, Method::POST, &format!("/api/automations/{id}/run"), None).await;
    assert_eq!(status, StatusCode::ACCEPTED);
    assert_eq!(run["run"]["trigger"], "manual");
    let (status, runs) = call(&router, Method::GET, &format!("/api/automations/{id}/runs?limit=5"), None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(runs["runs"].as_array().unwrap().len(), 1);
    let session_id = run["run"]["session_id"].as_str().unwrap().to_string();

    let (status, _) = call(&router, Method::DELETE, &format!("/api/automations/{id}"), None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, missing) = call(&router, Method::GET, &format!("/api/automations/{id}"), None).await;
    assert_eq!((status, missing["error"].clone()), (StatusCode::NOT_FOUND, json!("not_found")));
    let sid = session_id.parse().unwrap();
    assert!(h.state.db.get_session(&sid).unwrap().is_some(), "produced sessions survive deletion");
}

#[tokio::test]
async fn validation_errors_use_contract_codes() {
    let h = harness();
    let router = build_unprotected_router(h.state.clone(), false);
    let mut bad_schedule = body();
    bad_schedule["schedule"] = json!({"type": "cron", "expr": "nope"});
    let (status, err) = call(&router, Method::POST, "/api/automations", Some(bad_schedule)).await;
    assert_eq!((status, err["error"].clone()), (StatusCode::BAD_REQUEST, json!("invalid_schedule")));
    assert!(err["message"].as_str().unwrap().contains("5 fields"));
    let mut bad_ttl = body();
    bad_ttl["session_ttl_seconds"] = json!(5);
    let (status, err) = call(&router, Method::POST, "/api/automations", Some(bad_ttl)).await;
    assert_eq!((status, err["error"].clone()), (StatusCode::BAD_REQUEST, json!("invalid_input")));
    let (status, err) = call(&router, Method::PATCH, "/api/automations/missing", Some(json!({"name": "x"}))).await;
    assert_eq!((status, err["error"].clone()), (StatusCode::NOT_FOUND, json!("not_found")));
    let (status, _) = call(&router, Method::POST, "/api/automations/missing/run", None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn preview_has_no_side_effects() {
    let h = harness();
    let router = build_unprotected_router(h.state.clone(), false);
    let (status, preview) = call(&router, Method::POST, "/api/automations/preview", Some(json!({"schedule": {"type": "interval", "every_seconds": 3600}}))).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(preview["valid"], true);
    assert_eq!(preview["description"], "Every hour");
    assert_eq!(preview["next_runs"].as_array().unwrap().len(), 5);
    let (_, invalid) = call(&router, Method::POST, "/api/automations/preview", Some(json!({"schedule": {"type": "once", "at": "2001-01-01T00:00:00Z"}}))).await;
    assert_eq!(invalid["valid"], false);
    assert!(invalid["error"].as_str().unwrap().contains("past"));
    assert!(h.state.db.list_automations(None).unwrap().is_empty());
}

#[tokio::test]
async fn project_delete_cascades_automations() {
    let h = harness();
    let router = build_unprotected_router(h.state.clone(), false);
    let (_, created) = call(&router, Method::POST, "/api/automations", Some(body())).await;
    let (status, _) = call(&router, Method::DELETE, &format!("/api/projects/{PROJECT}"), None).await;
    assert!(status.is_success(), "{status}");
    assert!(h.state.db.get_automation(created["id"].as_str().unwrap()).unwrap().is_none());
}
