use std::path::PathBuf;

use chrono::Utc;
use mahcode_core::tool::{AsyncTool, ToolContext, ToolError};
use mahcode_core::{MessageId, Session, SessionId};
use serde_json::json;

use super::MemoryTool;
use crate::automation_test_support::{PROJECT, harness};
use crate::db::ProjectRecord;
use crate::db_memories::{MemoryKind, MemoryScope, MemorySource, MemoryStatus, NewMemory};

fn ctx(session_id: SessionId) -> ToolContext {
    ToolContext::new(session_id, MessageId::new(), PathBuf::from("/tmp"))
}

fn create_session(state: &crate::AppState, project_id: &str, automation_id: Option<&str>) -> SessionId {
    let session = Session::new("Code", project_id, None);
    state.db.insert_session(&session).unwrap();
    if let Some(id) = automation_id {
        state.db.set_session_automation(&session.id, id).unwrap();
    }
    session.id
}

#[tokio::test]
async fn remember_search_list_dedupe_and_forget() {
    let h = harness();
    let sid = create_session(&h.state, PROJECT, None);
    let tool = MemoryTool::new(h.state.clone());
    let c = ctx(sid);

    // Remember project memory
    let res = tool
        .execute(
            &c,
            "c1",
            json!({
                "action": "remember",
                "content": "  Use cargo clippy -D warnings  ",
                "kind": "tooling",
                "scope": "project"
            }),
        )
        .await
        .unwrap();
    assert!(res.output.contains("Saved memory:"));
    assert!(res.output.contains("(tooling, project) Use cargo clippy -D warnings"));

    // Dedupe case-insensitively and bump confirm_count
    let dedup = tool
        .execute(
            &c,
            "c2",
            json!({
                "action": "remember",
                "content": "use CARGO clippy -d warnings",
                "kind": "tooling",
                "scope": "project"
            }),
        )
        .await
        .unwrap();
    assert!(dedup.output.contains("Confirmed existing memory:"));
    let listed = h
        .state
        .db
        .list_memories(&Default::default())
        .unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].confirm_count, 2);
    assert_eq!(listed[0].source, MemorySource::Agent);
    assert_eq!(listed[0].confidence, 0.8);
    let mem_id = listed[0].id.clone();

    // Search
    let search = tool
        .execute(&c, "c3", json!({ "action": "search", "query": "clippy" }))
        .await
        .unwrap();
    assert!(search.output.contains(&mem_id));

    // List
    let list = tool
        .execute(&c, "c4", json!({ "action": "list", "kind": "tooling" }))
        .await
        .unwrap();
    assert!(list.output.contains(&mem_id));

    // Forget -> marks rejected (not deleted)
    let forgot = tool
        .execute(&c, "c5", json!({ "action": "forget", "id": mem_id }))
        .await
        .unwrap();
    assert!(forgot.output.contains("marked rejected"));
    let row = h.state.db.get_memory(&mem_id).unwrap().unwrap();
    assert_eq!(row.status, MemoryStatus::Rejected);

    // Validation: empty or >500 chars rejected
    let empty_err = tool
        .execute(
            &c,
            "c6",
            json!({ "action": "remember", "content": "   ", "kind": "other" }),
        )
        .await
        .unwrap_err();
    assert!(matches!(empty_err, ToolError::InvalidArguments(_)));

    let long_err = tool
        .execute(
            &c,
            "c7",
            json!({ "action": "remember", "content": "a".repeat(501), "kind": "other" }),
        )
        .await
        .unwrap_err();
    assert!(matches!(long_err, ToolError::InvalidArguments(_)));
}

#[tokio::test]
async fn scope_and_project_isolation() {
    let h = harness();
    h.state
        .db
        .insert_project(&ProjectRecord {
            id: "other-proj".into(),
            path: "/tmp/other-proj".into(),
            name: "other".into(),
            created_at: Utc::now(),
        })
        .unwrap();

    let other_mem = h
        .state
        .db
        .insert_memory(NewMemory {
            scope: MemoryScope::Project,
            project_id: Some("other-proj".into()),
            kind: MemoryKind::ProjectFact,
            content: "Secret other project fact".into(),
            evidence_json: "[]".into(),
            confidence: 0.9,
            status: MemoryStatus::Active,
            source: MemorySource::User,
        })
        .unwrap();
    let global_mem = h
        .state
        .db
        .insert_memory(NewMemory {
            scope: MemoryScope::Global,
            project_id: None,
            kind: MemoryKind::UserPreference,
            content: "Global preference fact".into(),
            evidence_json: "[]".into(),
            confidence: 0.9,
            status: MemoryStatus::Active,
            source: MemorySource::User,
        })
        .unwrap();

    let sid = create_session(&h.state, PROJECT, None);
    let tool = MemoryTool::new(h.state.clone());
    let c = ctx(sid);

    let list = tool.execute(&c, "c8", json!({ "action": "list" })).await.unwrap();
    assert!(list.output.contains(&global_mem.id));
    assert!(!list.output.contains(&other_mem.id));

    let err = tool
        .execute(&c, "c9", json!({ "action": "forget", "id": other_mem.id }))
        .await
        .unwrap_err();
    assert!(matches!(err, ToolError::ExecutionFailed(_)));
    assert_eq!(
        h.state.db.get_memory(&other_mem.id).unwrap().unwrap().status,
        MemoryStatus::Active
    );
}

#[tokio::test]
async fn automation_sessions_can_search_but_not_remember_or_forget() {
    let h = harness();
    let mem = h
        .state
        .db
        .insert_memory(NewMemory {
            scope: MemoryScope::Global,
            project_id: None,
            kind: MemoryKind::Workflow,
            content: "Always run tests".into(),
            evidence_json: "[]".into(),
            confidence: 1.0,
            status: MemoryStatus::Active,
            source: MemorySource::User,
        })
        .unwrap();

    let sid = create_session(&h.state, PROJECT, Some("auto-1"));
    let tool = MemoryTool::new(h.state.clone());
    let c = ctx(sid);

    let search = tool
        .execute(&c, "c10", json!({ "action": "search", "query": "tests" }))
        .await
        .unwrap();
    assert!(search.output.contains(&mem.id));

    let rem_err = tool
        .execute(
            &c,
            "c11",
            json!({ "action": "remember", "content": "New fact", "kind": "other" }),
        )
        .await
        .unwrap_err();
    assert!(matches!(rem_err, ToolError::ExecutionFailed(_)));

    let fgt_err = tool
        .execute(&c, "c12", json!({ "action": "forget", "id": mem.id }))
        .await
        .unwrap_err();
    assert!(matches!(fgt_err, ToolError::ExecutionFailed(_)));
}
