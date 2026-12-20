//! HTTP tests for session `permission_mode` on `GET` and `PATCH /api/sessions/{id}`.

use super::*;
use crate::db_migrations_permissions::PermissionMode;
use mahcode_core::SystemEvent;
use tokio::sync::broadcast::Receiver;

async fn create_session(harness: &Harness, project_id: &str) -> String {
    let payload = json!({ "project_id": project_id, "agent": "Code" });
    let body = response_json(
        &harness.router,
        Method::POST,
        "/api/sessions",
        Some(payload.to_string()),
    )
    .await;
    body["id"].as_str().expect("session id").to_string()
}

fn drain(rx: &mut Receiver<SystemEvent>) -> Vec<SystemEvent> {
    let mut events = Vec::new();
    while let Ok(event) = rx.try_recv() {
        events.push(event);
    }
    events
}

async fn patch_raw(router: &Router, path: &str, body: Value) -> (StatusCode, String) {
    let req = Request::builder()
        .method(Method::PATCH)
        .uri(path)
        .header(CONTENT_TYPE, "application/json")
        .body(Body::from(body.to_string()))
        .unwrap();
    let resp = router.clone().oneshot(req).await.unwrap();
    let status = resp.status();
    let bytes = to_bytes(resp.into_body(), BODY_LIMIT).await.unwrap();
    (status, String::from_utf8_lossy(&bytes).to_string())
}

#[tokio::test]
async fn get_and_patch_session_permission_mode_lifecycle() {
    let harness = harness().await;
    let project_id = seed_project(&harness.router, "/tmp/perm-lifecycle", "Perm").await;
    let id = create_session(&harness, &project_id).await;
    let session_id = SessionId::from_str(&id).unwrap();
    let mut rx = harness.state.event_bus.subscribe();

    let fresh = response_json(
        &harness.router,
        Method::GET,
        &format!("/api/sessions/{id}"),
        None,
    )
    .await;
    assert_eq!(fresh["permission_mode"], Value::Null);
    assert_eq!(fresh["effective_permission_mode"], json!("full-access"));
    assert_eq!(
        fresh["permission_modes"],
        json!(["ask", "accept-edits", "full-access"])
    );

    // Changing app default updates effective mode while session override is null.
    harness
        .state
        .db
        .set_default_permission_mode(PermissionMode::Ask)
        .unwrap();
    let inherited = response_json(
        &harness.router,
        Method::GET,
        &format!("/api/sessions/{id}"),
        None,
    )
    .await;
    assert_eq!(inherited["permission_mode"], Value::Null);
    assert_eq!(inherited["effective_permission_mode"], json!("ask"));

    // PATCH sets an explicit mode and emits SessionMetadataChanged.
    let _ = drain(&mut rx);
    let patched = response_json(
        &harness.router,
        Method::PATCH,
        &format!("/api/sessions/{id}"),
        Some(json!({ "permission_mode": "accept-edits" }).to_string()),
    )
    .await;
    assert_eq!(patched["permission_mode"], json!("accept-edits"));

    let events = drain(&mut rx);
    assert!(events.iter().any(|e| matches!(
        e,
        SystemEvent::SessionMetadataChanged { session_id: sid, .. } if *sid == session_id
    )));

    let after_set = response_json(
        &harness.router,
        Method::GET,
        &format!("/api/sessions/{id}"),
        None,
    )
    .await;
    assert_eq!(after_set["permission_mode"], json!("accept-edits"));
    assert_eq!(after_set["effective_permission_mode"], json!("accept-edits"));

    // PATCH with null resets to inherit.
    let _ = drain(&mut rx);
    let reset = response_json(
        &harness.router,
        Method::PATCH,
        &format!("/api/sessions/{id}"),
        Some(json!({ "permission_mode": null }).to_string()),
    )
    .await;
    assert_eq!(reset["permission_mode"], Value::Null);

    let events = drain(&mut rx);
    assert!(events.iter().any(|e| matches!(
        e,
        SystemEvent::SessionMetadataChanged { session_id: sid, .. } if *sid == session_id
    )));
}

#[tokio::test]
async fn codex_session_rejects_ask_with_422_and_lists_supported_modes() {
    let harness = harness().await;
    let project_id = seed_project(&harness.router, "/tmp/perm-codex", "Codex").await;
    let id = create_session(&harness, &project_id).await;
    let session_id = SessionId::from_str(&id).unwrap();
    harness
        .state
        .db
        .set_last_engine(&session_id, "codex")
        .unwrap();

    let got = response_json(
        &harness.router,
        Method::GET,
        &format!("/api/sessions/{id}"),
        None,
    )
    .await;
    assert_eq!(
        got["permission_modes"],
        json!(["accept-edits", "full-access"])
    );

    let mut rx = harness.state.event_bus.subscribe();
    let (status, body) = patch_raw(
        &harness.router,
        &format!("/api/sessions/{id}"),
        json!({ "permission_mode": "ask" }),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    let parsed: Value = serde_json::from_str(&body).expect("json error");
    assert_eq!(parsed, json!({ "error": "unsupported_permission_mode" }));
    assert!(drain(&mut rx).is_empty(), "rejected patch must not emit events");

    let (ok_status, _) = patch_raw(
        &harness.router,
        &format!("/api/sessions/{id}"),
        json!({ "permission_mode": "accept-edits" }),
    )
    .await;
    assert_eq!(ok_status, StatusCode::OK);
}
