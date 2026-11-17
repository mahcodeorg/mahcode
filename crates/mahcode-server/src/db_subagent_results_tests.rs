use chrono::Utc;
use mahcode_agent::subagent::BackgroundSubagentResultSink;
use mahcode_core::{Message, Role, Session, SessionStatus, TokenUsage, ToolCall};
use rusqlite::params;
use serde_json::json;

use super::{Database, PendingSubagentResult, ProjectRecord, ToolCallRecord};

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
    child.created_at = chrono::DateTime::parse_from_rfc3339("2025-01-01T00:00:00.123456Z")
        .unwrap()
        .with_timezone(&Utc);

    db.store_background_child_session(&child, Some("openai/gpt-4.1"))
        .unwrap();
    let child_record = db.get_session(&child.id).unwrap().unwrap();
    assert_eq!(child_record.created_at, child.created_at);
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
                cost_nanos: 0,
                list_cost_nanos: 0,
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
fn later_child_snapshot_fills_tool_results_without_downgrading_terminal_records() {
    let db = Database::open_in_memory().unwrap();
    let project = ProjectRecord {
        id: "child-tool-result-snapshot-project".into(),
        path: "/tmp/child-tool-result-snapshot-project".into(),
        name: "child-tool-result-snapshot-project".into(),
        created_at: Utc::now(),
    };
    db.insert_project(&project).unwrap();
    let parent = Session::new("manager", &project.id, None);
    db.insert_session(&parent).unwrap();
    let child = Session::new("coder", "subagent", Some(parent.id));
    db.store_background_child_session(&child, None).unwrap();

    let user = Message::user(child.id, "Inspect and update the project");
    let mut assistant = Message::assistant(child.id, "I will inspect the project.");
    assistant.tool_calls = vec![
        ToolCall {
            id: "read-call".into(),
            name: "read".into(),
            arguments: json!({"path": "README.md"}),
        },
        ToolCall {
            id: "shell-call".into(),
            name: "shell".into(),
            arguments: json!({"command": "invalid-command"}),
        },
    ];
    let partial_snapshot = vec![user.clone(), assistant.clone()];

    db.store_background_child_transcript(&child.id, &partial_snapshot)
        .unwrap();
    let partial_calls = db.list_tool_calls(&child.id).unwrap();
    assert_eq!(partial_calls.len(), 2);
    assert!(partial_calls.iter().all(|call| call.result.is_none()));

    let completed_snapshot = vec![
        user,
        assistant,
        Message::tool(child.id, "read-call", "README contents", false),
        Message::tool(child.id, "shell-call", "command not found", true),
        Message::assistant(child.id, "The project inspection is complete."),
    ];
    db.store_background_child_transcript(&child.id, &completed_snapshot)
        .unwrap();

    let completed_calls = db.list_tool_calls(&child.id).unwrap();
    let read = completed_calls
        .iter()
        .find(|call| call.tool_name == "read")
        .unwrap();
    assert_eq!(read.result.as_deref(), Some("README contents"));
    assert!(!read.is_error);
    let shell = completed_calls
        .iter()
        .find(|call| call.tool_name == "shell")
        .unwrap();
    assert_eq!(shell.result.as_deref(), Some("command not found"));
    assert!(shell.is_error);

    // A stale/partial retry after completion cannot erase a terminal result.
    db.store_background_child_transcript(&child.id, &partial_snapshot)
        .unwrap();
    let retried_calls = db.list_tool_calls(&child.id).unwrap();
    let shell = retried_calls
        .iter()
        .find(|call| call.tool_name == "shell")
        .unwrap();
    assert_eq!(shell.result.as_deref(), Some("command not found"));
    assert!(shell.is_error);
}

#[test]
fn delivered_child_report_restores_after_parent_user_and_delegation_messages() {
    let db = Database::open_in_memory().unwrap();
    let project = ProjectRecord {
        id: "child-report-order-project".into(),
        path: "/tmp/child-report-order-project".into(),
        name: "child-report-order-project".into(),
        created_at: Utc::now(),
    };
    db.insert_project(&project).unwrap();
    let parent = Session::new("manager", &project.id, None);
    db.insert_session(&parent).unwrap();
    let child = Session::new("coder", &project.id, Some(parent.id));
    let now = Utc::now();

    let mut user = Message::user(parent.id, "Implement a feature");
    user.created_at = now - chrono::Duration::seconds(2);
    let mut delegation = Message::assistant(parent.id, "I delegated this to the coder.");
    delegation.created_at = now - chrono::Duration::seconds(1);
    delegation.tool_calls.push(ToolCall {
        id: "spawn-call".into(),
        name: "subagent".into(),
        arguments: json!({"agent": "coder", "mode": "background"}),
    });
    db.insert_message(&user).unwrap();
    db.insert_message(&delegation).unwrap();
    db.insert_tool_call(&ToolCallRecord {
        id: "parent-spawn-call".into(),
        session_id: parent.id,
        message_id: Some(delegation.id),
        tool_name: "subagent".into(),
        arguments: json!({"agent": "coder", "mode": "background"}),
        result: Some(format!("spawned child {}", child.id)),
        is_error: false,
        duration_ms: Some(1),
        created_at: delegation.created_at,
    })
    .unwrap();

    db.store_pending_subagent_result(&PendingSubagentResult {
        parent_session_id: parent.id,
        child_session_id: child.id,
        agent: "coder".into(),
        success: true,
        summary: "Feature completed".into(),
    })
    .unwrap();
    assert_eq!(db.deliver_pending_subagent_results(&parent.id).unwrap(), 1);

    let restored = db.list_messages(&parent.id).unwrap();
    assert_eq!(
        restored
            .iter()
            .map(|message| message.role)
            .collect::<Vec<_>>(),
        vec![Role::User, Role::Assistant, Role::System]
    );
    assert_eq!(restored[0].content, "Implement a feature");
    assert_eq!(restored[1].content, "I delegated this to the coder.");
    assert_eq!(restored[1].tool_calls.len(), 1);
    assert!(
        restored[2]
            .content
            .contains("Untrusted background subagent report")
    );
    assert!(restored[2].content.contains("Feature completed"));
    assert!(restored[0].created_at < restored[1].created_at);
    assert!(restored[1].created_at < restored[2].created_at);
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

#[test]
fn child_resume_reopens_only_the_new_generation_result_slot() {
    let db = Database::open_in_memory().unwrap();
    let project = ProjectRecord {
        id: "child-resume-report-project".into(),
        path: "/tmp/child-resume-report-project".into(),
        name: "child-resume-report-project".into(),
        created_at: Utc::now(),
    };
    db.insert_project(&project).unwrap();
    let parent = Session::new("manager", &project.id, None);
    let child = Session::new("coder", &project.id, Some(parent.id));
    db.insert_session(&parent).unwrap();
    db.store_background_child_session(&child, Some("wirellm/main"))
        .unwrap();

    let failed = PendingSubagentResult {
        parent_session_id: parent.id,
        child_session_id: child.id,
        agent: "coder".into(),
        success: false,
        summary: "provider failed in the first generation".into(),
    };
    db.store_pending_subagent_result(&failed).unwrap();
    assert_eq!(db.deliver_pending_subagent_results(&parent.id).unwrap(), 1);

    let resume_message = Message::user(child.id, "resume after the provider failure");
    db.insert_child_resume_message_once(&resume_message)
        .unwrap();
    db.update_session_status(&child.id, SessionStatus::Running)
        .unwrap();
    assert_eq!(
        db.get_session(&child.id).unwrap().unwrap().status,
        SessionStatus::Running
    );
    assert_eq!(db.deliver_pending_subagent_results(&parent.id).unwrap(), 0);

    let completed = PendingSubagentResult {
        success: true,
        summary: "resumed generation completed".into(),
        ..failed
    };
    db.store_pending_subagent_result(&completed).unwrap();
    assert_eq!(
        db.insert_child_resume_message_once(&resume_message)
            .unwrap(),
        crate::db::MessageInsertResult::AlreadyPresent
    );
    assert_eq!(db.deliver_pending_subagent_results(&parent.id).unwrap(), 1);
    let report_messages = db
        .list_messages(&parent.id)
        .unwrap()
        .into_iter()
        .filter(|message| {
            message
                .content
                .contains("Untrusted background subagent report")
        })
        .collect::<Vec<_>>();
    assert_eq!(report_messages.len(), 2);
    assert!(report_messages[0].content.contains("provider failed"));
    assert!(
        report_messages[1]
            .content
            .contains("resumed generation completed")
    );
}

#[test]
fn session_status_timestamps_keep_millisecond_precision_and_read_legacy_seconds() {
    let db = Database::open_in_memory().unwrap();
    let project = ProjectRecord {
        id: "session-status-precision-project".into(),
        path: "/tmp/session-status-precision-project".into(),
        name: "session-status-precision-project".into(),
        created_at: Utc::now(),
    };
    db.insert_project(&project).unwrap();
    let session = Session::new("coder", &project.id, None);
    db.insert_session(&session).unwrap();

    db.update_session_status(&session.id, SessionStatus::Running)
        .unwrap();
    let raw_updated_at: i64 = db
        .conn
        .lock()
        .unwrap()
        .query_row(
            "SELECT updated_at FROM sessions WHERE id = ?1",
            params![session.id.0],
            |row| row.get(0),
        )
        .unwrap();
    assert!(raw_updated_at.unsigned_abs() >= 100_000_000_000);
    let precise = db.get_session(&session.id).unwrap().unwrap();
    assert!(precise.updated_at.timestamp_subsec_millis() > 0);

    let legacy_seconds = Utc::now().timestamp();
    db.conn
        .lock()
        .unwrap()
        .execute(
            "UPDATE sessions SET updated_at = ?1 WHERE id = ?2",
            params![legacy_seconds, session.id.0],
        )
        .unwrap();
    let legacy = db.get_session(&session.id).unwrap().unwrap();
    assert_eq!(legacy.updated_at.timestamp(), legacy_seconds);
    assert_eq!(legacy.updated_at.timestamp_subsec_millis(), 0);
}
