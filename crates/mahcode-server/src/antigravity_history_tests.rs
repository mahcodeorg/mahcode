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
    assert_eq!(turn.tool_calls[0].id, "agy-1");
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
    for (_turn_idx, turn) in turns.into_iter().enumerate() {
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
