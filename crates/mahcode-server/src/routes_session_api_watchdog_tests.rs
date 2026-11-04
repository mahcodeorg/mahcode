use super::*;

#[tokio::test]
async fn manual_stop_ignores_pending_child_reaction_for_wait_and_preserves_report() {
    let harness = harness();
    let project = crate::ProjectRecord {
        id: "project-manual-stop-pending-reaction".into(),
        path: harness._directory.path().to_string_lossy().into_owned(),
        name: "manual stop pending reaction".into(),
        created_at: Utc::now(),
    };
    harness.state.db.insert_project(&project).unwrap();
    let parent = Session::new("Code", &project.id, None);
    harness.state.db.insert_session(&parent).unwrap();
    harness.state.db.finish_session_run(&parent.id, SessionStatus::Idle, "cancelled").unwrap();
    let child = Session::new("reviewer", &project.id, Some(parent.id));
    harness.state.db.store_pending_subagent_result(&crate::db::PendingSubagentResult {
        parent_session_id: parent.id,
        child_session_id: child.id,
        agent: "reviewer".into(),
        success: true,
        summary: "keep this report for the next explicit user message".into(),
    }).unwrap();
    harness.state.db.set_stop_latch(
        &parent.id,
        crate::db::SessionStopSource::ManualUser,
    ).unwrap();

    let (status, report) = get_json(
        &harness.router,
        &format!("/api/v1/sessions/{}/wait?timeout_ms=0", parent.id),
    ).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(report["timed_out"], false);
    assert_eq!(report["processing"], false);
    assert!(harness.state.db.has_pending_reaction_for_tree(&[parent.id, child.id]).unwrap());
}
