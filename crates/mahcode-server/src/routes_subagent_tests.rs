//! Focused regression tests for background subagent report history.

use super::*;
use crate::db::PendingSubagentResult;

#[tokio::test]
async fn message_listing_delivers_pending_subagent_report_before_history_snapshot() {
    let harness = harness().await;
    let project_id = seed_project(&harness.router, "/tmp/proj", "Proj").await;
    let parent_id = seed_session(&harness.router, &project_id, "parent").await;
    let parent_id = SessionId::from_str(&parent_id).expect("parent id is a uuid");
    let child_id = SessionId::new();
    harness
        .db
        .store_pending_subagent_result(&PendingSubagentResult {
            parent_session_id: parent_id,
            child_session_id: child_id,
            agent: "rust-coder".into(),
            success: true,
            summary: "Finished while the parent was switched away.".into(),
        })
        .expect("completion is persisted while parent is not subscribed");

    let body = response_json(
        &harness.router,
        Method::GET,
        &format!("/api/sessions/{parent_id}/messages"),
        None,
    )
    .await;
    let list = body.as_array().expect("messages response is an array");
    assert_eq!(list.len(), 1, "the first history response includes report");
    let content = list[0]["content"].as_str().expect("report content");
    assert!(content.contains(&child_id.to_string()));
    assert!(content.contains("Finished while the parent was switched away."));
    assert_eq!(
        harness
            .db
            .deliver_pending_subagent_results(&parent_id)
            .expect("report delivery can be retried"),
        0,
        "the GET delivered the report before returning its history"
    );
}
