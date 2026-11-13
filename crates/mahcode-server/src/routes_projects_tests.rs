//! Project removal through `DELETE /api/projects/{id}`.

use super::*;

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

fn write_transcript(harness: &Harness, id: &str) -> std::path::PathBuf {
    let path = harness
        .transcript_mgr
        .session_path(&SessionId::from_str(id).unwrap());
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, "{}\n").unwrap();
    path
}

#[tokio::test]
async fn delete_empty_project_removes_registration() {
    let harness = harness().await;
    let project_id = seed_project(&harness.router, "/tmp/proj-empty", "Empty").await;
    let body = response_json(
        &harness.router,
        Method::DELETE,
        &format!("/api/projects/{project_id}"),
        None,
    )
    .await;
    assert_eq!(body["id"], project_id.as_str());
    assert_eq!(body["deleted_sessions"], json!([]));
    assert!(harness.db.get_project_by_id(&project_id).unwrap().is_none());
    let status = request_status(
        &harness.router,
        Method::GET,
        &format!("/api/projects/{project_id}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn delete_project_removes_session_trees_and_transcripts() {
    let harness = harness().await;
    let project_id = seed_project(&harness.router, "/tmp/proj-trees", "Trees").await;
    let other = seed_project(&harness.router, "/tmp/proj-other", "Other").await;
    let root = create_session(&harness, &project_id, None).await;
    let child = create_session(&harness, &project_id, Some(&root)).await;
    let second = create_session(&harness, &project_id, None).await;
    let kept = create_session(&harness, &other, None).await;
    let transcripts = [&root, &child, &second].map(|id| write_transcript(&harness, id));
    let kept_transcript = write_transcript(&harness, &kept);
    let mut rx = harness.state.event_bus.subscribe();

    let body = response_json(
        &harness.router,
        Method::DELETE,
        &format!("/api/projects/{project_id}"),
        None,
    )
    .await;
    let deleted = body["deleted_sessions"].as_array().expect("deleted list");
    assert_eq!(deleted.len(), 3);
    assert!(harness.db.get_project_by_id(&project_id).unwrap().is_none());
    assert!(harness.db.list_sessions(Some(&project_id)).unwrap().is_empty());
    for path in &transcripts {
        assert!(!path.exists(), "transcript {path:?} removed");
    }
    assert!(kept_transcript.exists(), "other project untouched");
    assert_eq!(harness.db.list_sessions(Some(&other)).unwrap().len(), 1);

    let mut deleted_events = 0;
    while let Ok(event) = rx.try_recv() {
        if matches!(event, mahcode_core::SystemEvent::SessionDeleted { .. }) {
            deleted_events += 1;
        }
    }
    assert_eq!(deleted_events, 3);
}

#[tokio::test]
async fn delete_project_with_running_session_conflicts_and_keeps_everything() {
    let harness = harness().await;
    let project_id = seed_project(&harness.router, "/tmp/proj-busy", "Busy").await;
    let idle = create_session(&harness, &project_id, None).await;
    let busy = create_session(&harness, &project_id, None).await;
    let idle_transcript = write_transcript(&harness, &idle);
    harness
        .db
        .update_session_status(&SessionId::from_str(&busy).unwrap(), SessionStatus::Running)
        .unwrap();

    let status = request_status(
        &harness.router,
        Method::DELETE,
        &format!("/api/projects/{project_id}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert!(harness.db.get_project_by_id(&project_id).unwrap().is_some());
    assert_eq!(harness.db.list_sessions(Some(&project_id)).unwrap().len(), 2);
    assert!(idle_transcript.exists(), "idle session untouched on conflict");
}

#[tokio::test]
async fn delete_unknown_project_is_not_found() {
    let harness = harness().await;
    let status = request_status(
        &harness.router,
        Method::DELETE,
        &format!("/api/projects/{UNKNOWN_ID}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}
