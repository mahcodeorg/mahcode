use chrono::Utc;
use mahcode_agent::subagent::BackgroundSubagentResultSink;
use mahcode_core::{Message, Role, Session, SessionStatus, TokenUsage, ToolCall};
use serde_json::json;

use super::{Database, PendingSubagentResult, ProjectRecord};

#[test]
fn background_child_metadata_and_transcript_are_durable_and_idempotent() {
    let db = Database::open_in_memory().unwrap();
    let project = ProjectRecord {
        id: "background-child-project".into(),
        path: "/tmp/background-child-project".into(),
        name: "background-child-project".into(),
        created_at: Utc::now(),
    };
    db.insert_project(&project).unwrap();
    let parent = Session::new("manager", &project.id, None);
    db.insert_session(&parent).unwrap();
    let mut child = Session::new("typescript-coder", "subagent", Some(parent.id));
    child.title = Some("Todo persistence task".into());

    db.store_background_child_session(&child, Some("openai/gpt-4.1"))
        .unwrap();
    let child_record = db.get_session(&child.id).unwrap().unwrap();
    assert_eq!(
        child_record.selected_model.as_deref(),
        Some("openai/gpt-4.1")
    );
    assert_eq!(child_record.parent_session_id, Some(parent.id));
    assert_eq!(child_record.project_id, project.id);
    assert_eq!(
        db.list_descendant_session_ids(&parent.id).unwrap(),
        vec![child.id]
    );

    let user = Message::user(child.id, "Add localStorage persistence");
    let assistant = Message {
        tool_calls: vec![ToolCall {
            id: "call_0".into(),
            name: "read".into(),
            arguments: json!({"path": "public/index.html"}),
        }],
        ..Message::assistant(child.id, "I will inspect the frontend.")
            .with_thinking("Checking existing storage behavior")
            .with_token_usage(TokenUsage {
                input_tokens: 1200,
                output_tokens: 34,
                ..TokenUsage::default()
            })
    };
    let tool_output = Message::tool(child.id, "call_0", "existing frontend source", false);
    let final_message = Message::assistant(child.id, "Persistence is implemented.");
    let transcript = vec![user, assistant, tool_output, final_message];

    db.store_background_child_transcript(&child.id, &transcript)
        .unwrap();
    db.store_background_child_transcript(&child.id, &transcript)
        .unwrap();

    let persisted = db.list_messages(&child.id).unwrap();
    assert_eq!(persisted.len(), transcript.len());
    assert_eq!(persisted[0].role, Role::User);
    assert_eq!(persisted[0].content, "Add localStorage persistence");
    assert_eq!(
        persisted[1].thinking.as_deref(),
        Some("Checking existing storage behavior")
    );
    assert_eq!(persisted[1].token_usage.unwrap().input_tokens, 1200);
    assert_eq!(persisted[1].tool_calls.len(), 1);
    assert_eq!(
        persisted[1].tool_calls[0].result.as_deref(),
        Some("existing frontend source")
    );
    assert_eq!(persisted[2].role, Role::Tool);
    assert_eq!(persisted[3].content, "Persistence is implemented.");

    db.complete_child_session(child.id, SessionStatus::Completed)
        .unwrap();
    assert_eq!(
        db.get_session(&child.id).unwrap().unwrap().status,
        SessionStatus::Completed
    );

    db.store_pending_subagent_result(&PendingSubagentResult {
        parent_session_id: parent.id,
        child_session_id: child.id,
        agent: child.agent,
        success: true,
        summary: "completed".into(),
    })
    .unwrap();
    assert_eq!(
        db.get_session(&child.id)
            .unwrap()
            .unwrap()
            .selected_model
            .as_deref(),
        Some("openai/gpt-4.1")
    );
}

#[test]
fn child_task_is_visible_before_runner_starts_without_duplicate_transcript_prompt() {
    let db = Database::open_in_memory().unwrap();
    let project = ProjectRecord {
        id: "child-prompt-project".into(),
        path: "/tmp/child-prompt-project".into(),
        name: "child-prompt-project".into(),
        created_at: Utc::now(),
    };
    db.insert_project(&project).unwrap();
    let parent = Session::new("manager", &project.id, None);
    db.insert_session(&parent).unwrap();
    let child = Session::new("rust-coder", "subagent", Some(parent.id));
    let prompt = "Implement the change and report verification.";

    db.store_background_child_session_with_prompt(&child, None, prompt)
        .unwrap();

    let before_start = db.list_messages(&child.id).unwrap();
    assert_eq!(before_start.len(), 1);
    assert_eq!(before_start[0].role, Role::User);
    assert_eq!(before_start[0].content, prompt);

    let transcript = vec![
        Message::user(child.id, prompt),
        Message::assistant(child.id, "The change is complete."),
    ];
    db.store_background_child_transcript(&child.id, &transcript)
        .unwrap();

    let after_completion = db.list_messages(&child.id).unwrap();
    assert_eq!(after_completion.len(), 2);
    assert_eq!(after_completion[0].content, prompt);
    assert_eq!(after_completion[1].content, "The change is complete.");
}

#[test]
fn descendant_lookup_includes_nested_children() {
    let db = Database::open_in_memory().unwrap();
    let project = ProjectRecord {
        id: "nested-child-project".into(),
        path: "/tmp/nested-child-project".into(),
        name: "nested-child-project".into(),
        created_at: Utc::now(),
    };
    db.insert_project(&project).unwrap();
    let parent = Session::new("manager", &project.id, None);
    db.insert_session(&parent).unwrap();
    let child = Session::new("coder", "subagent", Some(parent.id));
    db.store_background_child_session(&child, None).unwrap();
    let grandchild = Session::new("reviewer", "subagent", Some(child.id));
    db.store_background_child_session(&grandchild, None)
        .unwrap();

    let descendants = db.list_descendant_session_ids(&parent.id).unwrap();
    assert_eq!(descendants.len(), 2);
    assert!(descendants.contains(&child.id));
    assert!(descendants.contains(&grandchild.id));
}
