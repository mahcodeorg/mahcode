//! Pin/archive metadata and session deletion through `/api/sessions/{id}`.

use super::*;
use mahcode_core::SystemEvent;
use tokio::sync::broadcast::Receiver;

async fn create_session(harness: &Harness, project_id: &str, parent: Option<&str>) -> String {
    let mut payload = json!({ "project_id": project_id, "agent": "Code" });
    if let Some(parent) = parent {
        payload["parent_session_id"] = json!(parent);
    }
    let body = response_json(
        &harness.router,
        Method::POST,
        "/api/sessions",
        Some(payload.to_string()),
    )
    .await;
    body["id"].as_str().expect("session id").to_string()
}

async fn patch(harness: &Harness, id: &str, body: Value) -> Value {
    response_json(
        &harness.router,
        Method::PATCH,
        &format!("/api/sessions/{id}"),
        Some(body.to_string()),
    )
    .await
}

fn drain(rx: &mut Receiver<SystemEvent>) -> Vec<SystemEvent> {
    let mut events = Vec::new();
    while let Ok(event) = rx.try_recv() {
        events.push(event);
    }
    events
}

fn metadata_events(events: &[SystemEvent]) -> Vec<&SystemEvent> {
    events
        .iter()
        .filter(|event| matches!(event, SystemEvent::SessionMetadataChanged { .. }))
        .collect()
}

#[tokio::test]
async fn patch_pin_and_archive_round_trip_preserves_timestamps_and_emits_events() {
    let harness = harness().await;
    let project_id = seed_project(&harness.router, "/tmp/pin-archive", "Pins").await;
    let id = create_session(&harness, &project_id, None).await;
    let session_id = SessionId::from_str(&id).unwrap();
    let mut rx = harness.state.event_bus.subscribe();

    let fresh = response_json(
        &harness.router,
        Method::GET,
        &format!("/api/sessions/{id}"),
        None,
    )
    .await;
    assert!(fresh["pinned_at"].is_null() && fresh["archived_at"].is_null());

    let pinned = patch(&harness, &id, json!({ "pinned": true })).await;
    let pinned_at = pinned["pinned_at"]
        .as_str()
        .expect("pinned_at set")
        .to_string();
    assert!(pinned["archived_at"].is_null());
    let events = drain(&mut rx);
    let meta = metadata_events(&events);
    assert_eq!(meta.len(), 1);
    match meta[0] {
        SystemEvent::SessionMetadataChanged {
            session_id: sid,
            pinned_at,
            archived_at,
            ..
        } => {
            assert_eq!(*sid, session_id);
            assert!(pinned_at.is_some() && archived_at.is_none());
        }
        _ => unreachable!(),
    }

    // Re-pinning keeps the original timestamp and emits nothing new.
    tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    let repinned = patch(&harness, &id, json!({ "pinned": true })).await;
    assert_eq!(repinned["pinned_at"], json!(pinned_at));
    assert!(metadata_events(&drain(&mut rx)).is_empty());

    let archived = patch(&harness, &id, json!({ "archived": true })).await;
    let archived_at = archived["archived_at"]
        .as_str()
        .expect("archived_at set")
        .to_string();
    assert_eq!(
        archived["pinned_at"],
        json!(pinned_at),
        "archiving preserves pin"
    );
    assert_eq!(metadata_events(&drain(&mut rx)).len(), 1);
    let rearchived = patch(&harness, &id, json!({ "archived": true, "pinned": true })).await;
    assert_eq!(rearchived["archived_at"], json!(archived_at));
    assert_eq!(rearchived["pinned_at"], json!(pinned_at));

    // Archived sessions stay in the list; clients filter.
    let list = response_json(&harness.router, Method::GET, "/api/sessions", None).await;
    let listed = list
        .as_array()
        .unwrap()
        .iter()
        .find(|session| session["id"] == json!(id))
        .expect("archived session is still listed");
    assert_eq!(listed["archived_at"], json!(archived_at));
    assert_eq!(listed["pinned_at"], json!(pinned_at));

    // Rename keeps working and keeps emitting SessionRenamed.
    let renamed = patch(&harness, &id, json!({ "title": "Renamed" })).await;
    assert_eq!(renamed["title"], "Renamed");
    assert_eq!(renamed["pinned_at"], json!(pinned_at));
    let events = drain(&mut rx);
    assert!(events.iter().any(|event| matches!(
        event,
        SystemEvent::SessionRenamed { title, .. } if title == "Renamed"
    )));
    assert!(metadata_events(&events).is_empty());

    let cleared = patch(&harness, &id, json!({ "pinned": false, "archived": false })).await;
    assert!(cleared["pinned_at"].is_null() && cleared["archived_at"].is_null());
    let events = drain(&mut rx);
    let meta = metadata_events(&events);
    assert_eq!(meta.len(), 1);
    assert!(matches!(
        meta[0],
        SystemEvent::SessionMetadataChanged {
            pinned_at: None,
            archived_at: None,
            ..
        }
    ));

    let missing = request_status(
        &harness.router,
        Method::PATCH,
        &format!("/api/sessions/{UNKNOWN_ID}"),
        Some(json!({ "pinned": true }).to_string()),
    )
    .await;
    assert_eq!(missing, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn archiving_a_running_session_is_allowed() {
    let harness = harness().await;
    let project_id = seed_project(&harness.router, "/tmp/archive-running", "Run").await;
    let id = create_session(&harness, &project_id, None).await;
    harness
        .db
        .update_session_status(&SessionId::from_str(&id).unwrap(), SessionStatus::Running)
        .unwrap();
    let archived = patch(&harness, &id, json!({ "archived": true })).await;
    assert!(archived["archived_at"].is_string());
    assert_eq!(archived["status"], "running");
}

#[test]
fn metadata_and_deleted_events_use_stable_wire_tags() {
    let session_id = SessionId::new();
    let meta = serde_json::to_value(SystemEvent::SessionMetadataChanged {
        session_id,
        pinned_at: None,
        archived_at: None,
        workspace_id: None,
    })
    .unwrap();
    assert_eq!(
        meta,
        json!({
            "type": "session_metadata_changed",
            "session_id": session_id,
            "pinned_at": null,
            "archived_at": null
        })
    );
    let deleted = serde_json::to_value(SystemEvent::SessionDeleted { session_id }).unwrap();
    assert_eq!(
        deleted,
        json!({ "type": "session_deleted", "session_id": session_id })
    );
}

#[tokio::test]
async fn delete_removes_child_sessions_and_emits_deleted_events() {
    let harness = harness().await;
    let project_id = seed_project(&harness.router, "/tmp/delete-tree", "Tree").await;
    let parent = create_session(&harness, &project_id, None).await;
    let child = create_session(&harness, &project_id, Some(&parent)).await;
    let grandchild = create_session(&harness, &project_id, Some(&child)).await;
    let mut rx = harness.state.event_bus.subscribe();

    let status = request_status(
        &harness.router,
        Method::DELETE,
        &format!("/api/sessions/{parent}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    for id in [&parent, &child, &grandchild] {
        let status = request_status(
            &harness.router,
            Method::GET,
            &format!("/api/sessions/{id}"),
            None,
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{id} is deleted");
    }
    let deleted: Vec<SessionId> = drain(&mut rx)
        .into_iter()
        .filter_map(|event| match event {
            SystemEvent::SessionDeleted { session_id } => Some(session_id),
            _ => None,
        })
        .collect();
    assert_eq!(deleted.len(), 3);
    assert_eq!(deleted.last(), Some(&SessionId::from_str(&parent).unwrap()));

    let unknown = request_status(
        &harness.router,
        Method::DELETE,
        &format!("/api/sessions/{UNKNOWN_ID}"),
        None,
    )
    .await;
    assert_eq!(unknown, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn delete_cancels_a_running_session_before_removing_it() {
    let harness = harness().await;
    let project_id = seed_project(&harness.router, "/tmp/delete-running", "Running").await;
    let id = create_session(&harness, &project_id, None).await;
    let session_id = SessionId::from_str(&id).unwrap();
    harness
        .db
        .update_session_status(&session_id, SessionStatus::Running)
        .unwrap();
    let token = CancellationToken::new();
    harness
        .cancellations
        .write()
        .unwrap()
        .insert(session_id, token.clone());

    // Simulated runner: holds the turn lock until cancelled, then finishes
    // the run the way dispatch does.
    let guard = harness.db.turn_lock(session_id).lock_owned().await;
    let runner = {
        let db = Arc::clone(&harness.db);
        let cancellations = Arc::clone(&harness.cancellations);
        let token = token.clone();
        tokio::spawn(async move {
            token.cancelled().await;
            db.finish_session_run(&session_id, SessionStatus::Idle, "cancelled")
                .unwrap();
            cancellations.write().unwrap().remove(&session_id);
            drop(guard);
        })
    };

    let status = request_status(
        &harness.router,
        Method::DELETE,
        &format!("/api/sessions/{id}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert!(token.is_cancelled(), "running turn was cancelled");
    runner.await.expect("runner finished");
    assert!(harness.db.get_session(&session_id).unwrap().is_none());
    assert!(harness.cancellations.read().unwrap().is_empty());
}

#[tokio::test]
async fn delete_removes_a_stale_running_row_without_a_runner() {
    let harness = harness().await;
    let project_id = seed_project(&harness.router, "/tmp/delete-stale", "Stale").await;
    let id = create_session(&harness, &project_id, None).await;
    let session_id = SessionId::from_str(&id).unwrap();
    harness
        .db
        .update_session_status(&session_id, SessionStatus::Running)
        .unwrap();
    let status = request_status(
        &harness.router,
        Method::DELETE,
        &format!("/api/sessions/{id}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert!(harness.db.get_session(&session_id).unwrap().is_none());
}

#[tokio::test]
async fn patch_selected_model_emits_session_model_changed_event() {
    let models = std::collections::BTreeMap::from([(
        "openai/test-model".to_string(),
        crate::routes::ConfiguredModel {
            name: Some("Test model".to_string()),
            context_window_tokens: None,
            vision: None,
        },
    )]);
    let harness = harness_with_models(models).await;
    let project_id = seed_project(&harness.router, "/tmp/patch-model", "Model").await;
    let id = create_session(&harness, &project_id, None).await;
    let session_id = SessionId::from_str(&id).unwrap();
    let mut rx = harness.state.event_bus.subscribe();

    let updated = patch(&harness, &id, json!({ "selected_model": "openai/test-model" })).await;
    assert_eq!(updated["selected_model"], "openai/test-model");

    let events = drain(&mut rx);
    assert!(events.iter().any(|event| matches!(
        event,
        SystemEvent::SessionModelChanged {
            session_id: sid,
            selected_model: Some(model),
        } if *sid == session_id && model == "openai/test-model"
    )));
}

#[tokio::test]
async fn send_message_with_model_emits_session_model_changed_event() {
    let models = std::collections::BTreeMap::from([(
        "openai/test-model".to_string(),
        crate::routes::ConfiguredModel {
            name: Some("Test model".to_string()),
            context_window_tokens: None,
            vision: None,
        },
    )]);
    let harness = harness_with_models(models).await;
    let project_id = seed_project(&harness.router, "/tmp/send-model", "SendModel").await;
    let id = create_session(&harness, &project_id, None).await;
    let session_id = SessionId::from_str(&id).unwrap();
    let mut rx = harness.state.event_bus.subscribe();
    let api_router = crate::routes::build_router_with_api_security(
        harness.state.clone(),
        Some("test-bearer-token".into()),
        false,
    );

    let response = api_router
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri(format!("/api/v1/sessions/{id}/messages"))
                .header(CONTENT_TYPE, "application/json")
                .header(axum::http::header::AUTHORIZATION, "Bearer test-bearer-token")
                .body(Body::from(
                    json!({ "content": "hello", "model": "openai/test-model" }).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    let status = response.status();
    assert!(
        status == StatusCode::ACCEPTED || status == StatusCode::OK,
        "unexpected status: {status}"
    );

    let events = drain(&mut rx);
    assert!(events.iter().any(|event| matches!(
        event,
        SystemEvent::SessionModelChanged {
            session_id: sid,
            selected_model: Some(model),
        } if *sid == session_id && model == "openai/test-model"
    )));
}
