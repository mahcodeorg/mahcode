use std::io::Cursor;

use super::*;
use crate::db::Database;

#[test]
fn test_parse_transcript_reader_single_turn() {
    let raw = r#"
{"step_index":0,"source":"USER_EXPLICIT","type":"USER_INPUT","status":"DONE","created_at":"2026-11-15T18:00:00Z","content":"hello world"}
{"step_index":1,"source":"MODEL","type":"PLANNER_RESPONSE","status":"DONE","created_at":"2026-11-15T18:00:01Z","thinking":"let me think","tool_calls":[{"name":"read_file","args":{"path":"foo.rs"}}]}
{"step_index":2,"source":"MODEL","type":"GENERIC","status":"DONE","created_at":"2026-11-15T18:00:02Z","content":"fn main() {}"}
{"step_index":3,"source":"MODEL","type":"PLANNER_RESPONSE","status":"DONE","created_at":"2026-11-15T18:00:03Z","content":"Here is the file content."}
"#;

    let turns = parse_transcript_reader(Cursor::new(raw));
    assert_eq!(turns.len(), 1);

    let turn = &turns[0];
    assert_eq!(turn.user_prompt.as_deref(), Some("hello world"));
    assert_eq!(turn.assistant_thinking.as_deref(), Some("let me think"));
    assert_eq!(turn.assistant_content, "Here is the file content.");
    assert_eq!(turn.tool_calls.len(), 1);
    assert_eq!(turn.tool_calls[0].id, "agy-2");
    assert_eq!(turn.tool_calls[0].name, "read_file");
    assert_eq!(turn.tool_calls[0].result.as_deref(), Some("fn main() {}"));
}

#[test]
fn test_parse_transcript_reader_multiple_turns() {
    let raw = r#"
{"step_index":0,"type":"USER_INPUT","content":"turn 1"}
{"step_index":1,"type":"PLANNER_RESPONSE","content":"answer 1"}
{"step_index":2,"type":"USER_INPUT","content":"turn 2"}
{"step_index":3,"type":"PLANNER_RESPONSE","content":"answer 2"}
"#;

    let turns = parse_transcript_reader(Cursor::new(raw));
    assert_eq!(turns.len(), 2);
    assert_eq!(turns[0].user_prompt.as_deref(), Some("turn 1"));
    assert_eq!(turns[0].assistant_content, "answer 1");
    assert_eq!(turns[1].user_prompt.as_deref(), Some("turn 2"));
    assert_eq!(turns[1].assistant_content, "answer 2");
}

#[test]
fn test_sync_history_into_database() {
    let db = Database::open_in_memory().unwrap();
    let project = crate::db::ProjectRecord {
        id: "test-proj".to_string(),
        path: "/tmp".to_string(),
        name: "test".to_string(),
        created_at: Utc::now(),
    };
    db.insert_project(&project).unwrap();

    let mut session = mahcode_core::Session::new("antigravity", "test-proj", None);
    let session_id = session.id;
    session.title = Some("test session".to_string());
    db.insert_session(&session).unwrap();

    // Insert initial user message
    let user_msg = Message::user(session_id, "hello world");
    db.insert_message(&user_msg).unwrap();

    let raw = r#"
{"step_index":0,"type":"USER_INPUT","content":"hello world"}
{"step_index":1,"type":"PLANNER_RESPONSE","thinking":"thought trace","tool_calls":[{"name":"bash","args":{"cmd":"echo 42"}}]}
{"step_index":2,"type":"GENERIC","content":"42"}
{"step_index":3,"type":"PLANNER_RESPONSE","content":"Done!"}
"#;

    let turns = parse_transcript_reader(Cursor::new(raw));
    assert_eq!(turns.len(), 1);

    // Directly test the insertion logic as done in sync
    for turn in turns {
        let existing = db.list_messages(&session_id).unwrap();
        let assistant_exists = existing.iter().any(|m| m.role == Role::Assistant);
        assert!(!assistant_exists);

        let mut assistant = Message::assistant(session_id, &turn.assistant_content);
        assistant.id = MessageId::new();
        assistant.thinking = turn.assistant_thinking;
        assistant.created_at = turn.created_at;
        db.insert_message(&assistant).unwrap();

        for tc in turn.tool_calls {
            let record = ToolCallRecord {
                id: tc.id,
                session_id,
                message_id: Some(assistant.id),
                tool_name: tc.name,
                arguments: tc.arguments,
                result: tc.result,
                is_error: false,
                duration_ms: None,
                created_at: tc.created_at,
            };
            db.insert_tool_call(&record).unwrap();
        }
    }

    let messages = db.list_messages(&session_id).unwrap();
    assert_eq!(messages.len(), 2);
    assert_eq!(messages[0].role, Role::User);
    assert_eq!(messages[1].role, Role::Assistant);
    assert_eq!(messages[1].content, "Done!");
    assert_eq!(messages[1].thinking.as_deref(), Some("thought trace"));
    assert_eq!(messages[1].tool_calls.len(), 1);
    assert_eq!(messages[1].tool_calls[0].tool_name, "bash");
    assert_eq!(messages[1].tool_calls[0].result.as_deref(), Some("42"));
}

#[test]
fn test_read_antigravity_subagent_session_from_path() {
    let session_id = SessionId::new();
    let path = std::env::temp_dir().join(format!("agy-subagent-session-{session_id}.jsonl"));
    let raw = r#"
{"step_index":0,"source":"USER_EXPLICIT","type":"USER_INPUT","status":"DONE","created_at":"2026-11-15T18:00:00Z","content":"investigate issue"}
{"step_index":1,"source":"MODEL","type":"PLANNER_RESPONSE","status":"DONE","created_at":"2026-11-15T18:00:05Z","content":"done"}
"#;
    std::fs::write(&path, raw).unwrap();

    let session = read_antigravity_subagent_session_from_path(session_id, &path)
        .expect("should synthesize session record");
    let _ = std::fs::remove_file(&path);

    assert_eq!(session.id, session_id);
    assert_eq!(session.status, SessionStatus::Idle);
    assert_eq!(session.agent, "subagent");
    assert_eq!(session.project_id, "antigravity");
    assert_eq!(
        session.inference_session_id.as_deref(),
        Some(format!("agy:{session_id}").as_str())
    );
    assert_eq!(session.created_at.to_rfc3339(), "2026-11-15T18:00:00+00:00");
    assert_eq!(session.updated_at.to_rfc3339(), "2026-11-15T18:00:05+00:00");
    assert!(session.parent_session_id.is_none());
    assert!(session.title.is_none());

    let missing = std::env::temp_dir().join(format!("agy-missing-{session_id}.jsonl"));
    assert!(read_antigravity_subagent_session_from_path(session_id, &missing).is_none());
}

#[test]
fn test_read_antigravity_subagent_messages_from_path() {
    let session_id = SessionId::new();
    let path = std::env::temp_dir().join(format!("agy-subagent-msgs-{session_id}.jsonl"));
    let raw = r#"
{"step_index":0,"source":"USER_EXPLICIT","type":"USER_INPUT","status":"DONE","created_at":"2026-11-15T18:00:00Z","content":"check two files"}
{"step_index":1,"source":"MODEL","type":"PLANNER_RESPONSE","status":"DONE","created_at":"2026-11-15T18:00:01Z","thinking":"reading both files","tool_calls":[{"name":"read_file","args":{"path":"a.rs"}},{"name":"read_file","args":{"path":"b.rs"}}]}
{"step_index":2,"source":"MODEL","type":"GENERIC","status":"DONE","created_at":"2026-11-15T18:00:02Z","content":"contents of a"}
{"step_index":3,"source":"MODEL","type":"GENERIC","status":"ERROR","created_at":"2026-11-15T18:00:03Z","content":"contents of b"}
{"step_index":4,"source":"MODEL","type":"PLANNER_RESPONSE","status":"DONE","created_at":"2026-11-15T18:00:04Z","content":"Both files checked."}
"#;
    std::fs::write(&path, raw).unwrap();

    let messages = read_antigravity_subagent_messages_from_path(session_id, &path)
        .expect("should parse messages");
    let _ = std::fs::remove_file(&path);

    assert_eq!(messages.len(), 2);

    assert_eq!(messages[0].session_id, session_id);
    assert_eq!(messages[0].role, Role::User);
    assert_eq!(messages[0].content, "check two files");
    assert!(messages[0].thinking.is_none());
    assert!(messages[0].tool_calls.is_empty());

    assert_eq!(messages[1].session_id, session_id);
    assert_eq!(messages[1].role, Role::Assistant);
    assert_eq!(messages[1].content, "Both files checked.");
    assert_eq!(messages[1].thinking.as_deref(), Some("reading both files"));
    assert_eq!(messages[1].tool_calls.len(), 2);
    let ns: String = session_id
        .to_string()
        .chars()
        .filter(|c| *c != '-')
        .take(8)
        .collect();
    assert_eq!(messages[1].tool_calls[0].id, format!("agy-{ns}-2"));
    assert_eq!(
        messages[1].tool_calls[0].result.as_deref(),
        Some("contents of a")
    );
    assert!(!messages[1].tool_calls[0].is_error);
    assert_eq!(
        messages[1].tool_calls[1].result.as_deref(),
        Some("contents of b")
    );
    assert!(messages[1].tool_calls[1].is_error);
    assert_eq!(messages[1].tool_calls[0].tool_name, "read_file");
    assert_eq!(messages[1].tool_calls[0].message_id, Some(messages[1].id));
    assert_eq!(messages[1].tool_calls[1].id, format!("agy-{ns}-3"));
    assert_eq!(messages[1].tool_calls[1].tool_name, "read_file");
    assert_eq!(messages[1].tool_calls[1].message_id, Some(messages[1].id));

    let missing = std::env::temp_dir().join(format!("agy-missing-msgs-{session_id}.jsonl"));
    assert!(read_antigravity_subagent_messages_from_path(session_id, &missing).is_none());
}

#[test]
fn sync_is_idempotent_and_fills_late_results_without_duplicates() {
    let db = Database::open_in_memory().unwrap();
    db.insert_project(&crate::db::ProjectRecord {
        id: "p".into(),
        path: "/tmp".into(),
        name: "p".into(),
        created_at: Utc::now(),
    })
    .unwrap();
    let session = mahcode_core::Session::new("antigravity", "p", None);
    let session_id = db.insert_session(&session).unwrap();
    // A native-model answer before the switch to Antigravity.
    let mut native = Message::assistant(session_id, "native answer");
    native.created_at = "2026-11-16T09:00:00Z".parse().unwrap();
    db.insert_message(&native).unwrap();

    let dir = tempfile::TempDir::new().unwrap();
    let path = dir.path().join("transcript_full.jsonl");
    let conv = "0bca0c21-5aca-4eb9-bf05-bb2c78a97b7d";
    std::fs::write(
        &path,
        r#"{"step_index":0,"type":"USER_INPUT","created_at":"2026-11-16T10:00:00Z","content":"go"}
{"step_index":1,"type":"PLANNER_RESPONSE","created_at":"2026-11-16T10:00:01Z","content":"Run","tool_calls":[{"name":"run_command","args":{}},{"name":"read_file","args":{}}]}
{"step_index":2,"type":"GENERIC","status":"DONE","created_at":"2026-11-16T10:00:02Z","content":"out"}
"#,
    )
    .unwrap();

    assert_eq!(
        sync_antigravity_history_from_path(&db, &session_id, conv, &path).unwrap(),
        1
    );
    assert_eq!(
        sync_antigravity_history_from_path(&db, &session_id, conv, &path).unwrap(),
        0
    );
    let assistants: Vec<_> = db
        .list_messages(&session_id)
        .unwrap()
        .into_iter()
        .filter(|m| m.role == Role::Assistant)
        .collect();
    assert_eq!(assistants.len(), 2);
    assert_eq!(assistants[0].content, "native answer");
    assert!(assistants[0].tool_calls.is_empty());
    assert_eq!(assistants[1].tool_calls.len(), 2);
    assert_eq!(assistants[1].tool_calls[0].id, "agy-0bca0c21-2");
    assert!(assistants[1].tool_calls[1].result.is_none());

    // The second call's result and more content arrive later.
    let mut text = std::fs::read_to_string(&path).unwrap();
    text.push_str("{\"step_index\":3,\"type\":\"GENERIC\",\"status\":\"DONE\",\"created_at\":\"2026-11-16T10:00:03Z\",\"content\":\"file\"}\n");
    text.push_str("{\"step_index\":4,\"type\":\"PLANNER_RESPONSE\",\"created_at\":\"2026-11-16T10:00:04Z\",\"content\":\" done\"}\n");
    std::fs::write(&path, text).unwrap();
    sync_antigravity_history_from_path(&db, &session_id, conv, &path).unwrap();

    let last = db.list_messages(&session_id).unwrap().pop().unwrap();
    assert_eq!(last.content, "Run done");
    assert_eq!(last.tool_calls.len(), 2);
    assert_eq!(last.tool_calls[1].result.as_deref(), Some("file"));
}

#[test]
fn sync_leaves_live_persisted_step_messages_alone() {
    let db = Database::open_in_memory().unwrap();
    db.insert_project(&crate::db::ProjectRecord {
        id: "p".into(),
        path: "/tmp".into(),
        name: "p".into(),
        created_at: Utc::now(),
    })
    .unwrap();
    let session_id = db
        .insert_session(&mahcode_core::Session::new("antigravity", "p", None))
        .unwrap();
    // Live dispatch: prompt, then a tool step message, then the text after it.
    db.insert_message(&Message::user(session_id, "launch a subagent"))
        .unwrap();
    let tool_step = Message::assistant(session_id, "");
    db.insert_message(&tool_step).unwrap();
    db.insert_tool_call(&ToolCallRecord {
        id: "agy-0bca0c21-2".into(),
        session_id,
        message_id: Some(tool_step.id),
        tool_name: "invoke_subagent".into(),
        arguments: serde_json::json!({}),
        result: Some("{}".into()),
        is_error: false,
        duration_ms: None,
        created_at: Utc::now(),
    })
    .unwrap();
    db.insert_message(&Message::assistant(session_id, "Launched."))
        .unwrap();

    let dir = tempfile::TempDir::new().unwrap();
    let path = dir.path().join("transcript_full.jsonl");
    std::fs::write(
        &path,
        r#"{"step_index":0,"type":"USER_INPUT","created_at":"2020-01-01T00:00:00Z","content":"<USER_REQUEST>launch a subagent</USER_REQUEST>"}
{"step_index":1,"type":"PLANNER_RESPONSE","created_at":"2020-01-01T00:00:01Z","tool_calls":[{"name":"invoke_subagent","args":{}}]}
{"step_index":2,"type":"GENERIC","status":"DONE","created_at":"2020-01-01T00:00:02Z","content":"{}"}
{"step_index":3,"type":"PLANNER_RESPONSE","created_at":"2020-01-01T00:00:03Z","content":"Launched."}
"#,
    )
    .unwrap();

    let before = db.list_messages(&session_id).unwrap();
    assert_eq!(
        sync_antigravity_history_from_path(&db, &session_id, "0bca0c21-5aca", &path).unwrap(),
        0
    );
    let after = db.list_messages(&session_id).unwrap();
    assert_eq!(after.len(), before.len());
    assert_eq!(after[1].tool_calls.len(), 1);
    assert_eq!(after[2].content, "Launched.");
}

#[test]
fn sync_writes_child_turn_below_its_prompt() {
    let db = Database::open_in_memory().unwrap();
    db.insert_project(&crate::db::ProjectRecord {
        id: "p".into(),
        path: "/tmp".into(),
        name: "p".into(),
        created_at: Utc::now(),
    })
    .unwrap();
    let session_id = db
        .insert_session(&mahcode_core::Session::new("general", "p", None))
        .unwrap();
    // The prompt row is written a little after the engine's (second-truncated) step time.
    let mut prompt = Message::user(session_id, "Reply BANANA");
    prompt.created_at = "2020-01-01T00:00:00.400Z".parse().unwrap();
    db.insert_message(&prompt).unwrap();

    let dir = tempfile::TempDir::new().unwrap();
    let path = dir.path().join("transcript_full.jsonl");
    std::fs::write(
        &path,
        r#"{"step_index":0,"type":"USER_INPUT","created_at":"2020-01-01T00:00:00Z","content":"Reply BANANA"}
{"step_index":1,"type":"PLANNER_RESPONSE","created_at":"2020-01-01T00:00:00Z","content":"BANANA"}
"#,
    )
    .unwrap();
    assert_eq!(
        sync_antigravity_history_from_path(&db, &session_id, "c", &path).unwrap(),
        1
    );
    assert_eq!(
        sync_antigravity_history_from_path(&db, &session_id, "c", &path).unwrap(),
        0
    );
    let messages = db.list_messages(&session_id).unwrap();
    assert_eq!(messages.len(), 2);
    assert_eq!(messages[0].role, Role::User);
    assert_eq!(messages[1].content, "BANANA");
}

#[test]
fn sync_repairs_truncated_live_args_from_transcript() {
    let db = Database::open_in_memory().unwrap();
    db.insert_project(&crate::db::ProjectRecord {
        id: "p".into(),
        path: "/tmp".into(),
        name: "p".into(),
        created_at: Utc::now(),
    })
    .unwrap();
    let session_id = db
        .insert_session(&mahcode_core::Session::new("antigravity", "p", None))
        .unwrap();
    db.insert_message(&Message::user(session_id, "fix the sidebar"))
        .unwrap();
    // Live dispatch persisted the edit call while only `Path` had streamed.
    let tool_step = Message::assistant(session_id, "");
    db.insert_message(&tool_step).unwrap();
    db.insert_tool_call(&ToolCallRecord {
        id: "agy-062604b3-2".into(),
        session_id,
        message_id: Some(tool_step.id),
        tool_name: "edit_file".into(),
        arguments: serde_json::json!({ "Path": "/r/Sidebar.tsx" }),
        result: Some("Made 1 replacement".into()),
        is_error: false,
        duration_ms: None,
        created_at: Utc::now(),
    })
    .unwrap();
    db.insert_message(&Message::assistant(session_id, "Done."))
        .unwrap();

    let dir = tempfile::TempDir::new().unwrap();
    let path = dir.path().join("transcript_full.jsonl");
    std::fs::write(
        &path,
        r#"{"step_index":0,"type":"USER_INPUT","created_at":"2020-01-01T00:00:00Z","content":"fix the sidebar"}
{"step_index":1,"type":"PLANNER_RESPONSE","created_at":"2020-01-01T00:00:01Z","tool_calls":[{"name":"edit_file","args":{"Path":"/r/Sidebar.tsx","Target":"old","Replacement":"new"}}]}
{"step_index":2,"type":"GENERIC","status":"DONE","created_at":"2020-01-01T00:00:02Z","content":"Made 1 replacement"}
{"step_index":3,"type":"PLANNER_RESPONSE","created_at":"2020-01-01T00:00:03Z","content":"Done."}
"#,
    )
    .unwrap();

    sync_antigravity_history_from_path(&db, &session_id, "062604b3", &path).unwrap();
    let calls = db.list_tool_calls(&session_id).unwrap();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].arguments,
        serde_json::json!({ "Path": "/r/Sidebar.tsx", "Target": "old", "Replacement": "new" })
    );
    assert_eq!(calls[0].result.as_deref(), Some("Made 1 replacement"));
    // The repair must not duplicate messages.
    assert_eq!(db.list_messages(&session_id).unwrap().len(), 3);
}

#[test]
fn sync_never_downgrades_full_live_args() {
    let db = Database::open_in_memory().unwrap();
    db.insert_project(&crate::db::ProjectRecord {
        id: "p".into(),
        path: "/tmp".into(),
        name: "p".into(),
        created_at: Utc::now(),
    })
    .unwrap();
    let session_id = db
        .insert_session(&mahcode_core::Session::new("antigravity", "p", None))
        .unwrap();
    db.insert_message(&Message::user(session_id, "hi")).unwrap();
    let tool_step = Message::assistant(session_id, "");
    db.insert_message(&tool_step).unwrap();
    db.insert_tool_call(&ToolCallRecord {
        id: "agy-062604b3-2".into(),
        session_id,
        message_id: Some(tool_step.id),
        tool_name: "run_command".into(),
        arguments: serde_json::json!({ "CommandLine": "ls", "WaitMsBeforeAsync": 5000, "Extra": true }),
        result: Some("ok".into()),
        is_error: false,
        duration_ms: None,
        created_at: Utc::now(),
    })
    .unwrap();
    db.insert_message(&Message::assistant(session_id, "done"))
        .unwrap();

    let dir = tempfile::TempDir::new().unwrap();
    let path = dir.path().join("transcript_full.jsonl");
    std::fs::write(
        &path,
        r#"{"step_index":0,"type":"USER_INPUT","created_at":"2020-01-01T00:00:00Z","content":"hi"}
{"step_index":1,"type":"PLANNER_RESPONSE","created_at":"2020-01-01T00:00:01Z","tool_calls":[{"name":"run_command","args":{"CommandLine":"ls"}}]}
{"step_index":2,"type":"GENERIC","status":"DONE","created_at":"2020-01-01T00:00:02Z","content":"ok"}
{"step_index":3,"type":"PLANNER_RESPONSE","created_at":"2020-01-01T00:00:03Z","content":"done"}
"#,
    )
    .unwrap();

    sync_antigravity_history_from_path(&db, &session_id, "062604b3", &path).unwrap();
    let calls = db.list_tool_calls(&session_id).unwrap();
    assert_eq!(calls.len(), 1);
    // Live args were richer than the transcript summary: untouched.
    assert_eq!(calls[0].arguments["Extra"], true);
}

#[test]
fn parse_splits_background_task_continuation_into_new_assistant_segment() {
    let raw = r#"
{"step_index":0,"type":"USER_INPUT","created_at":"2026-11-16T10:00:00Z","content":"all deployed to cloud?"}
{"step_index":1,"type":"PLANNER_RESPONSE","created_at":"2026-11-16T10:00:01Z","content":"The previous deploy was interrupted ...","tool_calls":[{"name":"run_command","args":{"CommandLine":"deploy --all"}}]}
{"step_index":2,"type":"GENERIC","status":"RUNNING","created_at":"2026-11-16T10:00:02Z","content":"background task started"}
{"step_index":3,"type":"SYSTEM_MESSAGE","created_at":"2026-11-16T10:00:04Z","content":"[Message] sender=062604b3-2bc6-4772-bef4-0ebe825e86ea/task-229 ... content=Task id \"task-229\" finished with result: ..."}
{"step_index":4,"type":"PLANNER_RESPONSE","created_at":"2026-11-16T10:00:05Z","content":"All deployed everywhere: yes"}
"#;

    let turns = parse_transcript_reader(Cursor::new(raw));
    assert_eq!(turns.len(), 2);

    // First turn: the user prompt with the interrupted reply.
    assert_eq!(
        turns[0].user_prompt.as_deref(),
        Some("all deployed to cloud?")
    );
    assert_eq!(
        turns[0].assistant_content,
        "The previous deploy was interrupted ..."
    );
    assert!(!turns[0].system_triggered);
    assert_eq!(turns[0].tool_calls.len(), 1);
    assert_eq!(turns[0].tool_calls[0].name, "run_command");
    assert_eq!(
        turns[0].tool_calls[0].result.as_deref(),
        Some("background task started")
    );

    // Second turn: the background-task continuation, no user prompt.
    assert_eq!(turns[1].user_prompt, None);
    assert!(turns[1].system_triggered);
    assert_eq!(turns[1].assistant_content, "All deployed everywhere: yes");
    assert_eq!(turns[1].tool_calls.len(), 0);
}

#[test]
fn sync_inserts_background_task_continuation_once() {
    let db = Database::open_in_memory().unwrap();
    db.insert_project(&crate::db::ProjectRecord {
        id: "p".into(),
        path: "/tmp".into(),
        name: "p".into(),
        created_at: Utc::now(),
    })
    .unwrap();
    let session_id = db
        .insert_session(&mahcode_core::Session::new("antigravity", "p", None))
        .unwrap();
    // Pin the prompt well before the transcript times so turn keys sort in step order.
    let mut user_msg = Message::user(session_id, "all deployed to cloud?");
    user_msg.created_at = "2026-11-16T09:00:00Z".parse().unwrap();
    db.insert_message(&user_msg).unwrap();

    let dir = tempfile::TempDir::new().unwrap();
    let path = dir.path().join("transcript_full.jsonl");

    let truncated = r#"
{"step_index":0,"type":"USER_INPUT","created_at":"2026-11-16T10:00:00Z","content":"all deployed to cloud?"}
{"step_index":1,"type":"PLANNER_RESPONSE","created_at":"2026-11-16T10:00:01Z","content":"The previous deploy was interrupted ...","tool_calls":[{"name":"run_command","args":{"CommandLine":"deploy --all"}}]}
{"step_index":2,"type":"GENERIC","status":"RUNNING","created_at":"2026-11-16T10:00:02Z","content":"background task started"}
"#;

    let system_message = r#"{"step_index":3,"type":"SYSTEM_MESSAGE","created_at":"2026-11-16T10:00:04Z","content":"[Message] sender=062604b3-2bc6-4772-bef4-0ebe825e86ea/task-229 ... content=Task id \"task-229\" finished with result: ..."}"#;
    let continuation = r#"{"step_index":4,"type":"PLANNER_RESPONSE","created_at":"2026-11-16T10:00:05Z","content":"All deployed everywhere: yes"}"#;

    let full = format!(
        "{}\n{}\n{}\n",
        truncated.trim_end(),
        system_message,
        continuation
    );

    std::fs::write(&path, truncated).unwrap();

    // First sync: only the interrupted reply exists.
    assert_eq!(
        sync_antigravity_history_from_path(&db, &session_id, "062604b3-2bc6", &path).unwrap(),
        1
    );
    let messages = db.list_messages(&session_id).unwrap();
    let assistants: Vec<_> = messages
        .iter()
        .filter(|m| m.role == Role::Assistant)
        .collect();
    assert_eq!(assistants.len(), 1);
    assert_eq!(
        assistants[0].content,
        "The previous deploy was interrupted ..."
    );

    // Second sync: the full transcript adds the continuation as a new assistant message.
    std::fs::write(&path, &full).unwrap();
    assert_eq!(
        sync_antigravity_history_from_path(&db, &session_id, "062604b3-2bc6", &path).unwrap(),
        1
    );
    let messages = db.list_messages(&session_id).unwrap();
    let assistants: Vec<_> = messages
        .iter()
        .filter(|m| m.role == Role::Assistant)
        .collect();
    assert_eq!(assistants.len(), 2);
    assert_eq!(
        assistants[0].content,
        "The previous deploy was interrupted ..."
    );
    assert_eq!(assistants[1].content, "All deployed everywhere: yes");

    // Third sync: idempotent, adds nothing.
    assert_eq!(
        sync_antigravity_history_from_path(&db, &session_id, "062604b3-2bc6", &path).unwrap(),
        0
    );
    let messages = db.list_messages(&session_id).unwrap();
    let assistants: Vec<_> = messages
        .iter()
        .filter(|m| m.role == Role::Assistant)
        .collect();
    assert_eq!(assistants.len(), 2);
}

#[test]
fn sync_repairs_truncated_live_args_from_double_encoded_transcript() {
    let db = Database::open_in_memory().unwrap();
    db.insert_project(&crate::db::ProjectRecord {
        id: "p".into(),
        path: "/tmp".into(),
        name: "p".into(),
        created_at: Utc::now(),
    })
    .unwrap();
    let session_id = db
        .insert_session(&mahcode_core::Session::new("antigravity", "p", None))
        .unwrap();
    db.insert_message(&Message::user(session_id, "update helm"))
        .unwrap();
    let tool_step = Message::assistant(session_id, "");
    db.insert_message(&tool_step).unwrap();
    db.insert_tool_call(&ToolCallRecord {
        id: "agy-d80ddfab-145".into(),
        session_id,
        message_id: Some(tool_step.id),
        tool_name: "edit_file".into(),
        arguments: serde_json::json!({ "Path": "/r/values.yaml" }),
        result: Some("Made 1 replacement".into()),
        is_error: false,
        duration_ms: None,
        created_at: Utc::now(),
    })
    .unwrap();
    db.insert_tool_call(&ToolCallRecord {
        id: "agy-d80ddfab-146".into(),
        session_id,
        message_id: Some(tool_step.id),
        tool_name: "write_file".into(),
        arguments: serde_json::json!({ "Path": "/r/ingress.yaml" }),
        result: Some("Created file.".into()),
        is_error: false,
        duration_ms: None,
        created_at: Utc::now(),
    })
    .unwrap();
    db.insert_message(&Message::assistant(session_id, "Done."))
        .unwrap();

    // Real Antigravity transcript.jsonl double-encodes each arg value as a JSON string.
    let dir = tempfile::TempDir::new().unwrap();
    let path = dir.path().join("transcript.jsonl");
    std::fs::write(
        &path,
        r#"{"step_index":143,"type":"USER_INPUT","created_at":"2020-01-01T00:00:00Z","content":"update helm"}
{"step_index":144,"type":"PLANNER_RESPONSE","created_at":"2020-01-01T00:00:01Z","tool_calls":[{"name":"edit_file","args":{"Path":"\"/r/values.yaml\"","Target":"\"old\"","Replacement":"\"new\""}},{"name":"write_file","args":{"Path":"\"/r/ingress.yaml\"","Content":"\"kind: Ingress\"","Overwrite":"true"}}]}
{"step_index":145,"type":"GENERIC","status":"DONE","created_at":"2020-01-01T00:00:02Z","content":"Made 1 replacement"}
{"step_index":146,"type":"GENERIC","status":"DONE","created_at":"2020-01-01T00:00:03Z","content":"Created file."}
{"step_index":147,"type":"PLANNER_RESPONSE","created_at":"2020-01-01T00:00:04Z","content":"Done."}
"#,
    )
    .unwrap();

    sync_antigravity_history_from_path(&db, &session_id, "d80ddfab-3e7c", &path).unwrap();
    let calls = db.list_tool_calls(&session_id).unwrap();
    assert_eq!(calls.len(), 2);
    assert_eq!(
        calls[0].arguments,
        serde_json::json!({ "Path": "/r/values.yaml", "Target": "old", "Replacement": "new" })
    );
    assert_eq!(
        calls[1].arguments,
        serde_json::json!({ "Path": "/r/ingress.yaml", "Content": "kind: Ingress", "Overwrite": true })
    );
}

#[test]
fn sync_repairs_inflated_cumulative_token_usage() {
    let db = Database::open_in_memory().unwrap();
    db.insert_project(&crate::db::ProjectRecord {
        id: "p".into(),
        path: "/tmp".into(),
        name: "p".into(),
        created_at: Utc::now(),
    })
    .unwrap();
    let session_id = db
        .insert_session(&mahcode_core::Session::new("antigravity", "p", None))
        .unwrap();
    db.insert_message(&Message::user(session_id, "check helm"))
        .unwrap();
    let mut reply = Message::assistant(session_id, "Done.");
    reply.token_usage = Some(mahcode_core::TokenUsage {
        input_tokens: 2_130_671,
        output_tokens: 83_000,
        reasoning_tokens: 36_000,
        cache_read_tokens: 18_000_000,
        cache_write_tokens: 0,
        cost_nanos: 0,
        list_cost_nanos: 0,
        ..Default::default()
    });
    db.insert_message(&reply).unwrap();

    let dir = tempfile::TempDir::new().unwrap();
    let path = dir.path().join("transcript.jsonl");
    std::fs::write(
        &path,
        r#"{"step_index":0,"type":"USER_INPUT","created_at":"2020-01-01T00:00:00Z","content":"check helm"}
{"step_index":1,"type":"PLANNER_RESPONSE","created_at":"2020-01-01T00:00:01Z","input_tokens":2000,"cache_read_tokens":250000,"output_tokens":100,"tool_calls":[{"name":"read_file","args":{"Path":"\"a\""}}]}
{"step_index":2,"type":"GENERIC","status":"DONE","created_at":"2020-01-01T00:00:02Z","content":"ok"}
{"step_index":3,"type":"PLANNER_RESPONSE","created_at":"2020-01-01T00:00:03Z","input_tokens":2798,"cache_read_tokens":262392,"output_tokens":500,"content":"Done."}
"#,
    )
    .unwrap();

    sync_antigravity_history_from_path(&db, &session_id, "d80ddfab-3e7c", &path).unwrap();
    let messages = db.list_messages(&session_id).unwrap();
    let usage = messages[1].token_usage.expect("repaired token_usage");
    assert_eq!(usage.input_tokens, 265_190);
    assert_eq!(usage.output_tokens, 600);
    assert_eq!(usage.cache_read_tokens, 512_392);
    assert_eq!(latest_context_tokens_from_path(&path), Some(265_190));
}

#[test]
fn lookup_tool_call_args_extracts_decoded_multi_call_args() {
    let dir = tempfile::TempDir::new().unwrap();
    let path = dir.path().join("transcript.jsonl");
    std::fs::write(
        &path,
        r#"{"step_index":349,"type":"PLANNER_RESPONSE","created_at":"2020-01-01T00:00:01Z","tool_calls":[{"name":"edit_file","args":{"Path":"\"/r/a.py\"","Target":"\"old1\"","Replacement":"\"new1\""}},{"name":"edit_file","args":{"Path":"\"/r/a.py\"","Target":"\"old2\"","Replacement":"\"new2\""}}]}
"#,
    )
    .unwrap();

    let first = lookup_tool_call_args_from_path(&path, "d80ddfab-3e7c", "agy-d80ddfab-350")
        .expect("first call args");
    let second = lookup_tool_call_args_from_path(&path, "d80ddfab-3e7c", "agy-d80ddfab-351")
        .expect("second call args");
    assert_eq!(first, serde_json::json!({"Path": "/r/a.py", "Target": "old1", "Replacement": "new1"}));
    assert_eq!(second, serde_json::json!({"Path": "/r/a.py", "Target": "old2", "Replacement": "new2"}));
}

#[test]
fn subagent_system_message_turn_sorts_after_initial_user_prompt() {
    let db = Database::open_in_memory().unwrap();
    let project = crate::db::ProjectRecord {
        id: "proj".to_string(),
        path: "/tmp".to_string(),
        name: "proj".to_string(),
        created_at: Utc::now(),
    };
    db.insert_project(&project).unwrap();

    let mut session = mahcode_core::Session::new("subagent", "proj", None);
    session.status = mahcode_core::SessionStatus::Idle;
    let session_id = session.id;
    db.insert_session(&session).unwrap();

    // mahcode records the subagent's task prompt with microsecond precision
    // slightly after the second-truncated transcript timestamp.
    let mut prompt = mahcode_core::Message::user(session_id, "Perform a thorough code review");
    prompt.created_at = chrono::DateTime::parse_from_rfc3339("2026-11-24T15:24:44.500000Z")
        .unwrap()
        .with_timezone(&Utc);
    db.insert_message(&prompt).unwrap();

    let dir = tempfile::TempDir::new().unwrap();
    let path = dir.path().join("transcript.jsonl");
    std::fs::write(
        &path,
        r#"{"step_index":0,"type":"SYSTEM_MESSAGE","created_at":"2026-11-24T15:24:44Z","content":"Perform a thorough code review"}
{"step_index":1,"type":"PLANNER_RESPONSE","created_at":"2026-11-24T15:24:44Z","tool_calls":[{"name":"send_message","args":{"Message":"findings"}}]}
{"step_index":2,"type":"GENERIC","status":"DONE","created_at":"2026-11-24T15:25:46Z","content":"sent"}
"#,
    )
    .unwrap();

    sync_antigravity_history_from_path(&db, &session_id, "35f09c7d", &path).unwrap();

    // Final PLANNER_RESPONSE arrives 1s later and should update the existing assistant row.
    std::fs::write(
        &path,
        r#"{"step_index":0,"type":"SYSTEM_MESSAGE","created_at":"2026-11-24T15:24:44Z","content":"Perform a thorough code review"}
{"step_index":1,"type":"PLANNER_RESPONSE","created_at":"2026-11-24T15:24:44Z","tool_calls":[{"name":"send_message","args":{"Message":"findings"}}]}
{"step_index":2,"type":"GENERIC","status":"DONE","created_at":"2026-11-24T15:25:46Z","content":"sent"}
{"step_index":3,"type":"PLANNER_RESPONSE","created_at":"2026-11-24T15:25:47Z","content":"Code review complete; findings have been sent to the parent agent."}
"#,
    )
    .unwrap();

    sync_antigravity_history_from_path(&db, &session_id, "35f09c7d", &path).unwrap();

    let messages = db.list_messages(&session_id).unwrap();
    assert_eq!(messages.len(), 2);
    assert_eq!(messages[0].role, mahcode_core::Role::User);
    assert_eq!(messages[1].role, mahcode_core::Role::Assistant);
    assert!(messages[1].created_at > messages[0].created_at);
    assert_eq!(messages[1].tool_calls.len(), 1);
    assert_eq!(
        messages[1].content,
        "Code review complete; findings have been sent to the parent agent."
    );
}

#[test]
fn child_transcript_splits_on_parent_send_message_wakes() {
    let db = Database::open_in_memory().unwrap();
    db.insert_project(&crate::db::ProjectRecord {
        id: "proj".to_string(),
        path: "/tmp".to_string(),
        name: "proj".to_string(),
        created_at: Utc::now(),
    })
    .unwrap();
    let parent = db
        .insert_session(&mahcode_core::Session::new("antigravity", "proj", None))
        .unwrap();
    let child_session = mahcode_core::Session::new("coder", "proj", Some(parent));
    let child_id = db.insert_session(&child_session).unwrap();
    let mut prompt = mahcode_core::Message::user(child_id, "Iteration 1");
    prompt.created_at = "2026-11-26T19:15:00Z".parse().unwrap();
    db.insert_message(&prompt).unwrap();

    let dir = tempfile::TempDir::new().unwrap();
    let path = dir.path().join("transcript_full.jsonl");
    let turn1 = r#"{"step_index":0,"type":"SYSTEM_MESSAGE","created_at":"2026-11-26T19:15:11Z","content":"[Message] timestamp=t sender=34c1d116-dd8a-4b0a-879b-9073b34ffb94 content=Iteration 1"}
{"step_index":1,"type":"PLANNER_RESPONSE","created_at":"2026-11-26T19:16:00Z","content":"Iteration 1 done."}"#;
    let turn2 = r#"{"step_index":2,"type":"SYSTEM_MESSAGE","created_at":"2026-11-26T19:22:01Z","content":"[Message] timestamp=t sender=34c1d116-dd8a-4b0a-879b-9073b34ffb94 content=Start Iteration 2"}
{"step_index":3,"type":"PLANNER_RESPONSE","created_at":"2026-11-26T19:23:00Z","tool_calls":[{"name":"edit_file","args":{"Path":"\"a.go\""}}]}
{"step_index":4,"type":"GENERIC","status":"DONE","created_at":"2026-11-26T19:23:01Z","content":"ok"}
{"step_index":5,"type":"PLANNER_RESPONSE","created_at":"2026-11-26T19:23:02Z","content":"Iteration 2 done."}"#;

    std::fs::write(&path, format!("{turn1}\n")).unwrap();
    assert_eq!(sync_antigravity_history_from_path(&db, &child_id, "child-conv", &path).unwrap(), 1);

    std::fs::write(&path, format!("{turn1}\n{turn2}\n")).unwrap();
    assert_eq!(sync_antigravity_history_from_path(&db, &child_id, "child-conv", &path).unwrap(), 1);

    let assistants: Vec<_> = db
        .list_messages(&child_id)
        .unwrap()
        .into_iter()
        .filter(|m| m.role == Role::Assistant)
        .collect();
    assert_eq!(assistants.len(), 2);
    assert_eq!(assistants[0].content, "Iteration 1 done.");
    assert_eq!(assistants[1].content, "Iteration 2 done.");
    assert_eq!(assistants[1].tool_calls.len(), 1);
    assert_eq!(assistants[1].tool_calls[0].tool_name, "edit_file");
}
