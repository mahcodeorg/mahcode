//! `POST`/`DELETE /api/sessions/{id}/read` and the event they broadcast.

use super::*;
use mahcode_core::{SessionStatus, SystemEvent};
use tokio::sync::broadcast::Receiver;

async fn create_session(harness: &Harness, path: &str) -> String {
    let project_id = seed_project(&harness.router, path, "Read").await;
    let body = response_json(
        &harness.router,
        Method::POST,
        "/api/sessions",
        Some(json!({ "project_id": project_id, "agent": "Code" }).to_string()),
    )
    .await;
    body["id"].as_str().expect("session id").to_string()
}

async fn read_request(harness: &Harness, method: Method, id: &str) -> Value {
    response_json(
        &harness.router,
        method,
        &format!("/api/sessions/{id}/read"),
        None,
    )
    .await
}

fn read_events(rx: &mut Receiver<SystemEvent>) -> Vec<(SessionId, bool, bool)> {
    let mut events = Vec::new();
    while let Ok(event) = rx.try_recv() {
        if let SystemEvent::SessionReadChanged {
            session_id,
            last_read_at,
            unread,
        } = event
        {
            events.push((session_id, last_read_at.is_some(), unread));
        }
    }
    events
}

#[tokio::test]
async fn read_and_unread_publish_the_derived_state() {
    let harness = harness().await;
    let id = create_session(&harness, "/tmp/read-events").await;
    let session_id = SessionId::from_str(&id).unwrap();
    harness
        .db
        .update_session_status(&session_id, SessionStatus::Idle)
        .expect("status");
    let mut rx = harness.state.event_bus.subscribe();

    let read = read_request(&harness, Method::POST, &id).await;
    assert_eq!(read["unread"], json!(false));
    assert_eq!(read_events(&mut rx), vec![(session_id, true, false)]);

    let unread = read_request(&harness, Method::DELETE, &id).await;
    assert_eq!(unread["unread"], json!(true));
    assert_eq!(read_events(&mut rx), vec![(session_id, false, true)]);
}

#[tokio::test]
async fn marking_a_running_session_unread_publishes_not_unread() {
    let harness = harness().await;
    let id = create_session(&harness, "/tmp/read-running").await;
    let session_id = SessionId::from_str(&id).unwrap();
    harness
        .db
        .update_session_status(&session_id, SessionStatus::Running)
        .expect("status");
    let mut rx = harness.state.event_bus.subscribe();

    let body = read_request(&harness, Method::DELETE, &id).await;
    assert_eq!(body["unread"], json!(false));
    assert_eq!(read_events(&mut rx), vec![(session_id, false, false)]);
}

#[tokio::test]
async fn unknown_session_publishes_nothing() {
    let harness = harness().await;
    let mut rx = harness.state.event_bus.subscribe();
    let missing = SessionId::new().to_string();

    for method in [Method::POST, Method::DELETE] {
        let body = read_request(&harness, method, &missing).await;
        assert_eq!(body["error"], json!("session_not_found"));
    }
    assert!(read_events(&mut rx).is_empty());
}

#[tokio::test]
async fn reading_at_the_instant_of_the_status_change_is_read() {
    let harness = harness().await;
    let id = create_session(&harness, "/tmp/read-instant").await;
    let session_id = SessionId::from_str(&id).unwrap();
    harness
        .db
        .update_session_status(&session_id, SessionStatus::Idle)
        .expect("status");
    let record = |db: &Database| db.get_session(&session_id).unwrap().unwrap();

    let changed_at = record(&harness.db).status_changed_at;
    harness
        .db
        .set_session_read_at(session_id, changed_at)
        .expect("read");
    assert!(!record(&harness.db).unread);
}
