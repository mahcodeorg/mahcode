use chrono::{DateTime, Utc};
use mahcode_core::{Message, Role, Session, ToolCall};
use serde_json::json;

use crate::ProjectRecord;
use crate::db::{Database, MessageInsertResult};

#[test]
fn monitored_child_history_orders_output_around_injected_message_after_reload() {
    let db = Database::open_in_memory().unwrap();
    let project = ProjectRecord {
        id: "child-message-order-project".into(),
        path: "/tmp/child-message-order-project".into(),
        name: "child-message-order-project".into(),
        created_at: Utc::now(),
    };
    db.insert_project(&project).unwrap();
    let parent = Session::new("manager", &project.id, None);
    db.insert_session(&parent).unwrap();
    let child = Session::new("coder", &project.id, Some(parent.id));
    db.store_background_child_session(&child, None).unwrap();

    let second = 1_800_000_000;
    // The injected user message reaches durable storage before the monitor's
    // next partial/full transcript snapshots.
    let mut injected = Message::user(child.id, "Continue from the previous work");
    injected.created_at = DateTime::from_timestamp(second, 500_000_000).unwrap();
    assert_eq!(
        db.insert_child_resume_message_once(&injected).unwrap(),
        MessageInsertResult::Inserted
    );

    let mut earlier_assistant = Message::assistant(child.id, "I inspected the files.");
    earlier_assistant.created_at = DateTime::from_timestamp(second, 100_000_000).unwrap();
    earlier_assistant.tool_calls = vec![ToolCall {
        id: "read-call".into(),
        name: "read".into(),
        arguments: json!({"path": "src/main.rs"}),
    }];
    // The first monitor snapshot has the tool call but not its result.
    db.store_background_child_transcript(&child.id, &[earlier_assistant.clone()])
        .unwrap();

    let mut earlier_tool = Message::tool(child.id, "read-call", "source contents", false);
    earlier_tool.created_at = DateTime::from_timestamp(second, 300_000_000).unwrap();
    let mut later_assistant = Message::assistant(child.id, "I will update the files.");
    later_assistant.created_at = DateTime::from_timestamp(second, 700_000_000).unwrap();
    later_assistant.tool_calls = vec![ToolCall {
        id: "shell-call".into(),
        name: "shell".into(),
        arguments: json!({"command": "invalid-command"}),
    }];
    let mut later_tool = Message::tool(child.id, "shell-call", "command not found", true);
    later_tool.created_at = DateTime::from_timestamp(second, 800_000_000).unwrap();
    let mut final_assistant = Message::assistant(child.id, "The work is complete.");
    final_assistant.created_at = DateTime::from_timestamp(second, 900_000_000).unwrap();

    let completed_snapshot = vec![
        earlier_assistant.clone(),
        earlier_tool.clone(),
        injected.clone(),
        later_assistant,
        later_tool,
        final_assistant,
    ];
    db.store_background_child_transcript(&child.id, &completed_snapshot)
        .unwrap();

    let restored = db.list_messages(&child.id).unwrap();
    assert_eq!(
        restored
            .iter()
            .map(|message| message.role)
            .collect::<Vec<_>>(),
        vec![
            Role::Assistant,
            Role::Tool,
            Role::User,
            Role::Assistant,
            Role::Tool,
            Role::Assistant,
        ]
    );
    assert_eq!(restored[0].content, "I inspected the files.");
    assert_eq!(restored[1].content, "source contents");
    assert_eq!(restored[2].content, "Continue from the previous work");
    assert_eq!(restored[3].content, "I will update the files.");
    assert_eq!(restored[4].content, "command not found");
    assert_eq!(restored[0].created_at, earlier_assistant.created_at);
    assert_eq!(restored[1].created_at, earlier_tool.created_at);
    assert_eq!(restored[2].created_at, injected.created_at);
    assert_eq!(restored[3].created_at, completed_snapshot[3].created_at);
    assert_eq!(restored[0].tool_calls.len(), 1);
    assert_eq!(
        restored[0].tool_calls[0].result.as_deref(),
        Some("source contents")
    );
    assert_eq!(
        restored[0].tool_calls[0].created_at,
        earlier_assistant.created_at
    );
    assert_eq!(
        restored[3].tool_calls[0].result.as_deref(),
        Some("command not found")
    );
    assert!(restored[3].tool_calls[0].is_error);
}
