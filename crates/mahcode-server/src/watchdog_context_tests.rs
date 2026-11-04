use chrono::Utc;

use crate::db::{Database, ProjectRecord, ToolCallRecord};
use mahcode_core::{Message, Session};

use super::transcript_snapshot;

#[test]
fn transcript_snapshot_strips_thinking_and_keeps_tool_call_with_origin() {
    let db = Database::open_in_memory().unwrap();
    db.insert_project(&ProjectRecord {
        id: "watchdog-context-project".into(),
        path: "/tmp/watchdog-context-project".into(),
        name: "watchdog-context".into(),
        created_at: Utc::now(),
    }).unwrap();
    let session = Session::new("Code", "watchdog-context-project", None);
    let session_id = session.id;
    db.insert_session(&session).unwrap();
    let mut assistant = Message::assistant(session_id, "I inspected the source.");
    assistant.thinking = Some("private reasoning excluded".into());
    db.insert_message(&assistant).unwrap();
    db.insert_tool_call(&ToolCallRecord {
        id: format!("{}:call_1", assistant.id),
        session_id,
        message_id: Some(assistant.id),
        tool_name: "read".into(),
        arguments: serde_json::json!({"path":"src/lib.rs"}),
        result: Some("file contents".into()),
        is_error: false,
        duration_ms: None,
        created_at: Utc::now(),
    }).unwrap();

    let snapshot = transcript_snapshot(&db, session_id, 20).unwrap();
    assert!(snapshot.content.contains("[assistant] I inspected the source."));
    assert!(snapshot.content.contains("[tool read"));
    assert!(snapshot.content.contains("file contents"));
    assert!(!snapshot.content.contains("private reasoning"));
}

#[test]
fn transcript_snapshot_keeps_latest_messages_with_multibyte_content() {
    let db = Database::open_in_memory().unwrap();
    db.insert_project(&ProjectRecord {
        id: "watchdog-context-long-project".into(),
        path: "/tmp/watchdog-context-long-project".into(),
        name: "watchdog-context-long".into(),
        created_at: Utc::now(),
    }).unwrap();
    let session = Session::new("Code", "watchdog-context-long-project", None);
    let session_id = session.id;
    db.insert_session(&session).unwrap();
    for index in 0..10 {
        let message = Message::user(session_id, format!("old-{index} {}", "雪".repeat(5000)));
        db.insert_message(&message).unwrap();
    }
    let latest = Message::user(session_id, "latest user request: continue the unfinished change");
    db.insert_message(&latest).unwrap();

    let snapshot = transcript_snapshot(&db, session_id, 20).unwrap();
    assert!(snapshot.content.contains("latest user request: continue the unfinished change"));
    assert!(!snapshot.content.contains("old-0"));
    assert!(snapshot.content.contains("old-9"));
}
