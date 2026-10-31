use super::{ChildHistoryLoadResult, ChildHistoryWorker};
use mahcode_core::SessionId;
use mahcode_server::SessionRecord;
use mahcode_tui::{App, SidePanelMode, SubagentInfo};

fn session(child_id: SessionId, parent_id: SessionId, model: Option<&str>) -> SessionRecord {
    serde_json::from_value(serde_json::json!({
        "id": child_id,
        "project_id": "project",
        "parent_session_id": parent_id,
        "agent": "coder",
        "title": "Child",
        "status": "completed",
        "selected_model": model,
        "created_at": "2025-01-01T00:00:00Z",
        "updated_at": "2025-01-01T00:00:01Z"
    }))
    .expect("session record deserializes")
}

fn app_with_child(parent_id: SessionId, child_id: SessionId) -> App {
    let mut app = App::new();
    app.active_session_id = Some(parent_id);
    app.active_model = Some("openai/parent-model".into());
    app.subagents.push(SubagentInfo {
        session_id: child_id,
        agent: "coder".into(),
        status: "completed".into(),
    });
    app.side_panel = SidePanelMode::Subagent(0);
    app
}

fn result(
    parent_id: SessionId,
    child_id: SessionId,
    generation: u64,
    selected_model: Option<&str>,
) -> ChildHistoryLoadResult {
    (
        parent_id,
        child_id,
        generation,
        Ok((session(child_id, parent_id, selected_model), Vec::new())),
    )
}

#[test]
fn stale_child_history_generation_cannot_replace_the_newer_request() {
    let parent_id = SessionId::new();
    let child_id = SessionId::new();
    let mut app = app_with_child(parent_id, child_id);
    let mut worker = ChildHistoryWorker::new(reqwest::Client::new(), "http://localhost".into());
    worker.pending.insert((parent_id, child_id), 4);

    worker.apply_result(
        &mut app,
        (parent_id, child_id, 3, Err("stale request".into())),
    );

    assert_eq!(worker.pending.get(&(parent_id, child_id)), Some(&4));
    assert!(app.status_hint.is_none());
}

#[test]
fn result_is_ignored_if_parent_or_child_detail_is_no_longer_selected() {
    let parent_id = SessionId::new();
    let other_parent = SessionId::new();
    let child_id = SessionId::new();
    let mut app = app_with_child(parent_id, child_id);
    let mut worker = ChildHistoryWorker::new(reqwest::Client::new(), "http://localhost".into());
    worker.pending.insert((parent_id, child_id), 1);
    app.active_session_id = Some(other_parent);

    worker.apply_result(
        &mut app,
        (parent_id, child_id, 1, Err("stale panel".into())),
    );

    assert!(app.status_hint.is_none());
    assert!(!app.subagent_views.contains_key(&child_id));
}

#[test]
fn explicit_child_model_is_preserved_instead_of_using_parent_model() {
    let parent_id = SessionId::new();
    let child_id = SessionId::new();
    let mut app = app_with_child(parent_id, child_id);
    let mut worker = ChildHistoryWorker::new(reqwest::Client::new(), "http://localhost".into());
    worker.pending.insert((parent_id, child_id), 1);

    worker.apply_result(
        &mut app,
        result(
            parent_id,
            child_id,
            1,
            Some("anthropic/explicit-child-model"),
        ),
    );

    assert_eq!(
        app.subagent_views[&child_id].model_id.as_deref(),
        Some("anthropic/explicit-child-model")
    );
}
