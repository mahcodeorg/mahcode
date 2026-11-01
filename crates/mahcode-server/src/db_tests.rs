//! Unit tests for the SQLite persistence engine.
//!
//! Lives in a sibling file per the project's mandatory test-separation rule:
//! never at the bottom of `db.rs`.

use chrono::{Duration, Utc};
use rusqlite::params;
use tempfile::tempdir;

use super::*;
use crate::db::{MessageInsertResult, PendingSubagentResult};
use mahcode_core::{
    Message, MessageId, Role, Session, SessionId, SessionStatus, TokenUsage, ToolCall,
};

const PROJECT_PATH: &str = "/tmp/mahcode-demo";
const PROJECT_NAME: &str = "mahcode-demo";

fn test_project() -> ProjectRecord {
    ProjectRecord {
        id: "proj-001".to_string(),
        path: PROJECT_PATH.to_string(),
        name: PROJECT_NAME.to_string(),
        created_at: Utc::now(),
    }
}

fn test_session(project_id: &str, parent: Option<SessionId>) -> Session {
    Session::new("coder", project_id, parent)
}

// ---------------------------------------------------------------------------
// open / PRAGMA / schema
// ---------------------------------------------------------------------------

#[test]
fn test_open_in_memory_initializes_pragmas_and_tables() {
    let db = Database::open_in_memory().expect("in-memory database opens");
    let conn = db.conn.lock().expect("database mutex poisoned");

    let journal_mode: String = conn
        .query_row("PRAGMA journal_mode", params![], |row| row.get(0))
        .expect("journal_mode pragma readable");
    // In-memory databases cannot run in WAL mode (SQLite limitation); they
    // report "memory". A file-backed database reports "wal" -- verified
    // below in test_file_backed_database_uses_wal_mode.
    assert!(
        journal_mode == "wal" || journal_mode == "memory",
        "unexpected journal mode: {journal_mode}"
    );

    let synchronous: i64 = conn
        .query_row("PRAGMA synchronous", params![], |row| row.get(0))
        .expect("synchronous pragma readable");
    assert_eq!(synchronous, 1); // NORMAL

    let foreign_keys: i64 = conn
        .query_row("PRAGMA foreign_keys", params![], |row| row.get(0))
        .expect("foreign_keys pragma readable");
    assert_eq!(foreign_keys, 1); // ON

    let busy_timeout: i64 = conn
        .query_row("PRAGMA busy_timeout", params![], |row| row.get(0))
        .expect("busy_timeout pragma readable");
    assert_eq!(busy_timeout, 5000);

    // In-memory databases cannot run in WAL mode (SQLite limitation), so the
    // journal mode pragma reports "memory" there; a file-backed database
    // (see test_file_backed_database_uses_wal_mode) reports "wal".
    assert!(
        journal_mode == "wal" || journal_mode == "memory",
        "unexpected journal mode: {journal_mode}"
    );

    let tables: Vec<String> = conn
        .prepare("SELECT name FROM sqlite_master WHERE type = 'table' ORDER BY name")
        .expect("schema query prepares")
        .query_map(params![], |row| row.get::<_, String>(0))
        .expect("schema query maps")
        .map(|row| row.expect("table name readable"))
        .collect();

    for expected in [
        "projects",
        "sessions",
        "messages",
        "tool_calls",
        "overseer_runs",
        "pending_subagent_results",
    ] {
        assert!(
            tables.contains(&expected.to_string()),
            "schema missing table '{expected}'"
        );
    }
}

#[test]
fn pending_subagent_results_are_durable_and_delivered_once() {
    let temp_dir = tempdir().expect("temporary directory is created");
    let path = temp_dir.path().join("subagent-results.sqlite");
    let db = Database::open(&path).expect("file-backed database opens");
    let project = test_project();
    db.insert_project(&project).unwrap();
    let parent = test_session(&project.id, None);
    db.insert_session(&parent).unwrap();
    let child = test_session(&project.id, Some(parent.id));
    let report = PendingSubagentResult {
        parent_session_id: parent.id,
        child_session_id: child.id,
        agent: "rust-coder".to_string(),
        success: true,
        summary: "Implemented the requested change.".to_string(),
    };

    let failed_report = PendingSubagentResult {
        success: false,
        summary: "The first run was canceled by an error.".to_string(),
        ..report.clone()
    };
    db.store_pending_subagent_result(&failed_report).unwrap();
    // A resumed generation updates the one undelivered inbox row instead of
    // producing a duplicate child report.
    db.store_pending_subagent_result(&report).unwrap();
    let persisted_child = db
        .get_session(&child.id)
        .unwrap()
        .expect("storing a completion creates the child metadata row");
    assert_eq!(persisted_child.project_id, project.id);
    assert_eq!(persisted_child.parent_session_id, Some(parent.id));
    assert_eq!(persisted_child.agent, "rust-coder");
    assert_eq!(persisted_child.status, SessionStatus::Completed);
    drop(db);

    let db = Database::open(&path).expect("file-backed database reopens");
    db.store_pending_subagent_result(&report).unwrap();

    assert_eq!(db.deliver_pending_subagent_results(&parent.id).unwrap(), 1);
    // Once delivered, a later report cannot create or rewrite a second entry.
    db.store_pending_subagent_result(&failed_report).unwrap();
    assert_eq!(db.deliver_pending_subagent_results(&parent.id).unwrap(), 0);

    let messages = db.list_messages(&parent.id).unwrap();
    assert_eq!(messages.len(), 1);
    assert_eq!(messages[0].role, Role::System);
    assert!(
        messages[0]
            .content
            .contains("Untrusted background subagent report")
    );
    assert!(
        messages[0]
            .content
            .contains("Implemented the requested change.")
    );
    assert!(!messages[0].content.contains("first run was canceled"));
}

#[test]
fn question_answer_completes_the_original_tool_call_once() {
    let db = Database::open_in_memory().unwrap();
    let project = test_project();
    db.insert_project(&project).unwrap();
    let session = test_session(&project.id, None);
    db.insert_session(&session).unwrap();
    let message_id = MessageId::new();
    let call_id = "question-call";
    db.insert_message(&Message {
        id: message_id,
        session_id: session.id,
        role: Role::Assistant,
        content: String::new(),
        tool_calls: Vec::new(),
        tool_results: Vec::new(),
        thinking: None,
        token_usage: None,
        created_at: Utc::now(),
    })
    .unwrap();
    db.insert_tool_call(&ToolCallRecord {
        id: format!("{message_id}:{call_id}"),
        session_id: session.id,
        message_id: Some(message_id),
        tool_name: "question".into(),
        arguments: serde_json::json!({"question":"Pick one","options":["A","B"]}),
        result: None,
        is_error: false,
        duration_ms: None,
        created_at: Utc::now(),
    })
    .unwrap();

    let pending = db.pending_question_call(&session.id).unwrap().unwrap();
    assert_eq!(pending.message_id, Some(message_id));
    assert!(
        db.answer_question_call(&session.id, message_id, call_id, "Selected: A")
            .unwrap()
    );
    assert!(
        !db.answer_question_call(&session.id, message_id, call_id, "duplicate")
            .unwrap()
    );
    assert!(db.pending_question_call(&session.id).unwrap().is_none());
    assert_eq!(
        db.list_tool_calls(&session.id).unwrap()[0]
            .result
            .as_deref(),
        Some("Selected: A")
    );
}

#[test]
fn opening_legacy_database_migrates_and_persists_opencode_session_id() {
    let temp_dir = tempdir().expect("temporary directory is created");
    let path = temp_dir.path().join("legacy.sqlite");
    let conn = rusqlite::Connection::open(&path).expect("legacy database opens");
    conn.execute_batch(
        "CREATE TABLE projects (id TEXT PRIMARY KEY, path TEXT NOT NULL UNIQUE, name TEXT NOT NULL, created_at INTEGER NOT NULL);
         CREATE TABLE sessions (
             id TEXT PRIMARY KEY,
             project_id TEXT NOT NULL,
             parent_session_id TEXT,
             agent TEXT NOT NULL,
             title TEXT,
             status TEXT NOT NULL,
             created_at INTEGER NOT NULL,
             updated_at INTEGER NOT NULL
         );",
    )
    .expect("legacy schema is created");
    let legacy_session_id = SessionId::new();
    conn.execute(
        "INSERT INTO projects (id, path, name, created_at) VALUES (?1, ?2, ?3, ?4)",
        params!["legacy-project", "/tmp/legacy", "legacy", 1_i64],
    )
    .expect("legacy project inserts");
    conn.execute(
        "INSERT INTO sessions (id, project_id, parent_session_id, agent, title, status, created_at, updated_at)
         VALUES (?1, ?2, NULL, ?3, NULL, ?4, ?5, ?6)",
        params![legacy_session_id.0, "legacy-project", "Code", "idle", 1_i64, 1_i64],
    )
    .expect("legacy session inserts");
    drop(conn);

    let db = Database::open(&path).expect("legacy database migrates");
    let has_column: bool = db
        .conn
        .lock()
        .unwrap()
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM pragma_table_info('sessions') WHERE name = 'selected_model')",
            [],
            |row| row.get(0),
        )
        .expect("migration column is present");
    assert!(has_column, "selected model migration should still run");
    let session_id = legacy_session_id;
    let session = db
        .get_session(&session_id)
        .expect("migrated session lookup succeeds")
        .expect("legacy session remains available");
    let opencode_session_id = session
        .opencode_session_id
        .expect("legacy sessions receive an OpenCode ID during migration");
    assert_native_opencode_session_id(&opencode_session_id);
    drop(db);

    let reopened = Database::open(&path).expect("legacy database reopens");
    assert_eq!(
        reopened
            .get_session(&session_id)
            .unwrap()
            .unwrap()
            .opencode_session_id
            .as_deref(),
        Some(opencode_session_id.as_str()),
        "migration must preserve the backfilled value on subsequent opens"
    );
}

fn assert_native_opencode_session_id(id: &str) {
    assert!(id.starts_with("ses_"));
    let suffix = &id["ses_".len()..];
    assert_eq!(suffix.len(), 26);
    assert!(suffix[..12].bytes().all(|byte| byte.is_ascii_hexdigit()));
    assert!(suffix[12..].bytes().all(|byte| {
        byte.is_ascii_digit() || byte.is_ascii_uppercase() || byte.is_ascii_lowercase()
    }));
}

#[test]
fn test_file_backed_database_uses_wal_mode() {
    let dir = tempdir().expect("temp directory creates");
    let path = dir.path().join("mahcode.db");
    let db = Database::open(&path).expect("file-backed database opens");
    let conn = db.conn.lock().expect("database mutex poisoned");

    let journal_mode: String = conn
        .query_row("PRAGMA journal_mode", params![], |row| row.get(0))
        .expect("journal_mode pragma readable");
    assert_eq!(journal_mode, "wal");

    // The schema tables exist in the new file database.
    let tables: Vec<String> = conn
        .prepare("SELECT name FROM sqlite_master WHERE type = 'table' ORDER BY name")
        .expect("schema query prepares")
        .query_map(params![], |row| row.get::<_, String>(0))
        .expect("schema query maps")
        .map(|row| row.expect("table name readable"))
        .collect();
    for expected in [
        "projects",
        "sessions",
        "messages",
        "tool_calls",
        "overseer_runs",
    ] {
        assert!(
            tables.contains(&expected.to_string()),
            "schema missing table '{expected}'"
        );
    }
}

#[test]
fn client_message_insert_is_idempotent_but_rejects_id_collisions() {
    let db = Database::open_in_memory().unwrap();
    let project = test_project();
    db.insert_project(&project).unwrap();
    let session = test_session(&project.id, None);
    db.insert_session(&session).unwrap();
    let message = Message::user(session.id, "retryable input");

    assert_eq!(
        db.insert_message_once(&message).unwrap(),
        MessageInsertResult::Inserted
    );
    assert_eq!(
        db.insert_message_once(&message).unwrap(),
        MessageInsertResult::AlreadyPresent
    );
    assert_eq!(db.list_messages(&session.id).unwrap().len(), 1);

    let mut collision = Message::user(session.id, "different content");
    collision.id = message.id;
    assert!(matches!(
        db.insert_message_once(&collision),
        Err(ServerError::BadRequest(_))
    ));
    assert_eq!(db.list_messages(&session.id).unwrap().len(), 1);
}

// ---------------------------------------------------------------------------
// Projects
// ---------------------------------------------------------------------------

#[test]
fn test_project_crud() {
    let db = Database::open_in_memory().expect("in-memory database opens");
    let project = test_project();

    // Insert then look up by id and path.
    db.insert_project(&project).expect("insert project");
    let by_id = db
        .get_project_by_id(&project.id)
        .expect("get project by id")
        .expect("project exists by id");
    assert_eq!(by_id.id, project.id);
    assert_eq!(by_id.path, project.path);
    assert_eq!(by_id.name, project.name);

    let by_path = db
        .get_project_by_path(PROJECT_PATH)
        .expect("get project by path")
        .expect("project exists by path");
    assert_eq!(by_path.id, project.id);

    // List returns the project.
    let projects = db.list_projects().expect("list projects");
    assert_eq!(projects.len(), 1);
    assert_eq!(projects[0].id, project.id);

    // Duplicate path is rejected.
    let duplicate = ProjectRecord {
        id: "proj-002".to_string(),
        ..project.clone()
    };
    let err = db
        .insert_project(&duplicate)
        .expect_err("duplicate path should fail");
    assert!(matches!(err, ServerError::DuplicatePath(_)));

    // A different path under a different id still inserts.
    let unique = ProjectRecord {
        id: "proj-002".to_string(),
        path: "/tmp/mahcode-other".to_string(),
        name: "other".to_string(),
        created_at: Utc::now(),
    };
    db.insert_project(&unique).expect("insert second project");
    assert_eq!(db.list_projects().expect("list projects").len(), 2);
}

// ---------------------------------------------------------------------------
// Sessions
// ---------------------------------------------------------------------------

#[test]
fn test_session_crud() {
    let db = Database::open_in_memory().expect("in-memory database opens");
    db.insert_project(&test_project()).expect("insert project");

    let session = test_session("proj-001", None);
    let session_id = session.id;
    db.insert_session(&session).expect("insert session");

    // Get by id.
    let got = db
        .get_session(&session_id)
        .expect("get session")
        .expect("session exists");
    assert_eq!(got.id, session_id);
    assert_eq!(got.project_id, "proj-001");
    assert_eq!(got.parent_session_id, None);
    assert_eq!(got.agent, "coder");
    assert_eq!(got.title, None);
    assert_eq!(got.status, SessionStatus::Running);
    assert_eq!(got.selected_model, None);
    let opencode_session_id = got
        .opencode_session_id
        .clone()
        .expect("new sessions have a persisted OpenCode ID");
    assert_native_opencode_session_id(&opencode_session_id);
    assert!(
        serde_json::to_value(&got)
            .unwrap()
            .get("opencode_session_id")
            .is_none(),
        "upstream inference identity stays internal to Mahcode"
    );

    // List all sessions.
    let all = db.list_sessions(None).expect("list all sessions");
    assert_eq!(all.len(), 1);

    // List by project.
    let by_project = db
        .list_sessions(Some("proj-001"))
        .expect("list sessions by project");
    assert_eq!(by_project.len(), 1);
    assert_eq!(by_project[0].id, session_id);
    assert_eq!(
        by_project[0].opencode_session_id.as_deref(),
        Some(opencode_session_id.as_str())
    );

    // Rename title.
    db.update_session_title(&session_id, Some("sprint planning".to_string()))
        .expect("update title");
    let got = db
        .get_session(&session_id)
        .expect("get session")
        .expect("session exists");
    assert_eq!(got.title, Some("sprint planning".to_string()));

    db.update_session_selected_model(&session_id, Some("openai/gpt-4o"))
        .expect("persist selected model");
    assert_eq!(
        db.get_session(&session_id)
            .unwrap()
            .unwrap()
            .selected_model
            .as_deref(),
        Some("openai/gpt-4o")
    );

    // Update status.
    db.update_session_status(&session_id, SessionStatus::Idle)
        .expect("update status");
    let got = db
        .get_session(&session_id)
        .expect("get session")
        .expect("session exists");
    assert_eq!(got.status, SessionStatus::Idle);
    assert!(got.updated_at >= got.created_at);

    // Unknown id updates fail.
    let unknown = SessionId::new();
    let err = db
        .update_session_status(&unknown, SessionStatus::Completed)
        .expect_err("updating unknown session should fail");
    assert!(matches!(err, ServerError::NotFoundSession(_)));

    // Delete.
    db.delete_session(&session_id).expect("delete session");
    assert!(db.get_session(&session_id).expect("get session").is_none());
    assert!(
        db.list_sessions(None)
            .expect("list all sessions")
            .is_empty()
    );

    // Deleting an unknown session fails.
    let err = db
        .delete_session(&session_id)
        .expect_err("deleting unknown session should fail");
    assert!(matches!(err, ServerError::NotFoundSession(_)));
}

#[test]
fn daemon_recovery_marks_interrupted_sessions_faulted_and_deletable() {
    let db = Database::open_in_memory().expect("in-memory database opens");
    db.insert_project(&test_project()).unwrap();
    let running = test_session("proj-001", None);
    let idle = Session {
        status: SessionStatus::Idle,
        ..test_session("proj-001", None)
    };
    db.insert_session(&running).unwrap();
    db.insert_session(&idle).unwrap();

    assert_eq!(crate::recover_interrupted_sessions(&db).unwrap(), 1);
    assert_eq!(
        db.get_session(&running.id).unwrap().unwrap().status,
        SessionStatus::Faulted
    );
    assert_eq!(
        db.get_session(&idle.id).unwrap().unwrap().status,
        SessionStatus::Idle
    );
    db.delete_session(&running.id)
        .expect("interrupted session is no longer treated as running");
}

// ---------------------------------------------------------------------------
// Subagent hierarchy (parent_session_id)
// ---------------------------------------------------------------------------

#[test]
fn opencode_session_id_survives_database_reopen() {
    let temp_dir = tempdir().expect("temporary directory is created");
    let path = temp_dir.path().join("session-affinity.sqlite");
    let session = test_session("proj-001", None);
    let session_id = session.id;
    let original_id = {
        let db = Database::open(&path).expect("database opens");
        db.insert_project(&test_project()).expect("project inserts");
        db.insert_session(&session).expect("session inserts");
        db.get_session(&session_id)
            .unwrap()
            .unwrap()
            .opencode_session_id
            .expect("session ID is persisted")
    };

    let reopened = Database::open(&path).expect("database reopens");
    assert_eq!(
        reopened
            .get_session(&session_id)
            .unwrap()
            .unwrap()
            .opencode_session_id
            .as_deref(),
        Some(original_id.as_str())
    );
}

#[test]
fn test_subagent_session_hierarchy() {
    let db = Database::open_in_memory().expect("in-memory database opens");
    db.insert_project(&test_project()).expect("insert project");

    let mut parent = test_session("proj-001", None);
    parent.status = SessionStatus::Idle;
    db.insert_session(&parent).expect("insert parent session");

    let child_a = test_session("proj-001", Some(parent.id));
    let child_b = test_session("proj-001", Some(parent.id));
    db.insert_session(&child_a).expect("insert child session a");
    db.insert_session(&child_b).expect("insert child session b");

    // Children carry the parent link.
    let got_a = db
        .get_session(&child_a.id)
        .expect("get child a")
        .expect("child a exists");
    assert_eq!(got_a.parent_session_id, Some(parent.id));

    let got_b = db
        .get_session(&child_b.id)
        .expect("get child b")
        .expect("child b exists");
    assert_eq!(got_b.parent_session_id, Some(parent.id));

    // The project lists all three sessions.
    let all = db
        .list_sessions(Some("proj-001"))
        .expect("list sessions by project");
    assert_eq!(all.len(), 3);

    // Deleting the parent cascades to children (ON DELETE CASCADE).
    db.delete_session(&parent.id)
        .expect("delete parent session");
    assert!(db.get_session(&parent.id).expect("get parent").is_none());
    assert!(db.get_session(&child_a.id).expect("get child a").is_none());
    assert!(db.get_session(&child_b.id).expect("get child b").is_none());
    assert!(
        db.list_sessions(Some("proj-001"))
            .expect("list sessions")
            .is_empty()
    );
}

#[test]
fn session_list_preserves_insertion_order_for_same_second_children() {
    let db = Database::open_in_memory().expect("in-memory database opens");
    db.insert_project(&test_project()).expect("insert project");

    let mut parent = test_session("proj-001", None);
    parent.created_at = Utc::now() - Duration::seconds(2);
    parent.updated_at = parent.created_at;
    db.insert_session(&parent).expect("insert parent session");

    let launch_time = Utc::now();
    // The first launched child has a lexically larger UUID than the second.
    // Both timestamps persist at second precision, so the ordering should be
    // determined by row insertion rather than by their random IDs.
    let mut first_launched = test_session("proj-001", Some(parent.id));
    first_launched.id =
        SessionId(uuid::Uuid::parse_str("ffffffff-ffff-4fff-8fff-ffffffffffff").unwrap());
    first_launched.created_at = launch_time;
    first_launched.updated_at = launch_time;

    let mut second_launched = test_session("proj-001", Some(parent.id));
    second_launched.id =
        SessionId(uuid::Uuid::parse_str("00000000-0000-4000-8000-000000000000").unwrap());
    second_launched.created_at = launch_time;
    second_launched.updated_at = launch_time;

    db.insert_session(&first_launched)
        .expect("insert first launched child");
    db.insert_session(&second_launched)
        .expect("insert second launched child");

    let children: Vec<SessionId> = db
        .list_sessions(Some("proj-001"))
        .expect("list sessions")
        .into_iter()
        .filter(|session| session.parent_session_id == Some(parent.id))
        .map(|session| session.id)
        .collect();
    assert_eq!(
        children,
        vec![first_launched.id, second_launched.id],
        "same-second children should retain insertion/launch order"
    );
}

// ---------------------------------------------------------------------------
// Messages (thinking traces + token usage JSON)
// ---------------------------------------------------------------------------

#[test]
fn test_message_persistence() {
    let db = Database::open_in_memory().expect("in-memory database opens");
    db.insert_project(&test_project()).expect("insert project");
    let session = test_session("proj-001", None);
    db.insert_session(&session).expect("insert session");

    let usage = TokenUsage {
        input_tokens: 1_234,
        output_tokens: 567,
        reasoning_tokens: 89,
        cache_read_tokens: 12,
        cache_write_tokens: 3,
    };
    let message = Message::assistant(session.id, "I will read the file first.")
        .with_thinking("I need to inspect src/lib.rs before editing it.")
        .with_token_usage(usage);
    let message_id = message.id;
    db.insert_message(&message).expect("insert message");

    let messages = db.list_messages(&session.id).expect("list messages");
    assert_eq!(messages.len(), 1);

    let got = messages
        .iter()
        .find(|m| m.content == "I will read the file first.")
        .expect("assistant message present");
    assert_eq!(got.id, message_id);
    assert_eq!(got.session_id, session.id);
    assert_eq!(got.role, Role::Assistant);
    assert_eq!(got.content, "I will read the file first.");
    assert_eq!(
        got.thinking,
        Some("I need to inspect src/lib.rs before editing it.".to_string())
    );
    assert_eq!(got.token_usage, Some(usage));

    // A message without thinking or token usage round-trips as None.
    let plain = Message::user(session.id, "ping");
    db.insert_message(&plain).expect("insert plain message");
    let messages = db.list_messages(&session.id).expect("list messages");
    assert_eq!(messages.len(), 2);
    let plain_got = messages
        .iter()
        .find(|m| m.content == "ping")
        .expect("user message present");
    assert_eq!(plain_got.id, plain.id);
    assert_eq!(plain_got.role, Role::User);
    assert_eq!(plain_got.content, "ping");
    assert!(plain_got.thinking.is_none());
    assert!(plain_got.token_usage.is_none());
}

// ---------------------------------------------------------------------------
// Tool calls
// ---------------------------------------------------------------------------

#[test]
fn test_tool_call_persistence() {
    let db = Database::open_in_memory().expect("in-memory database opens");
    db.insert_project(&test_project()).expect("insert project");
    let session = test_session("proj-001", None);
    db.insert_session(&session).expect("insert session");

    let message = Message::tool(session.id, "call-001", "file contents", false);
    db.insert_message(&message)
        .expect("insert tool result message");

    let call = ToolCallRecord {
        id: "tc-001".to_string(),
        session_id: session.id,
        message_id: Some(message.id),
        tool_name: "read".to_string(),
        arguments: serde_json::json!({ "path": "src/lib.rs" }),
        result: Some("file contents".to_string()),
        is_error: false,
        duration_ms: Some(42),
        created_at: Utc::now(),
    };
    db.insert_tool_call(&call).expect("insert tool call");

    let calls = db.list_tool_calls(&session.id).expect("list tool calls");
    assert_eq!(calls.len(), 1);

    let got = &calls[0];
    assert_eq!(got.id, "tc-001");
    assert_eq!(got.session_id, session.id);
    assert_eq!(got.message_id, Some(message.id));
    assert_eq!(got.tool_name, "read");
    assert_eq!(got.arguments, serde_json::json!({ "path": "src/lib.rs" }));
    assert_eq!(got.result, Some("file contents".to_string()));
    assert!(!got.is_error);
    assert_eq!(got.duration_ms, Some(42));

    // An errored call without a message or result.
    let failing = ToolCallRecord {
        id: "tc-002".to_string(),
        session_id: session.id,
        message_id: None,
        tool_name: "shell".to_string(),
        arguments: serde_json::json!({ "command": "false" }),
        result: None,
        is_error: true,
        duration_ms: None,
        created_at: Utc::now(),
    };
    db.insert_tool_call(&failing)
        .expect("insert failing tool call");
    let calls = db.list_tool_calls(&session.id).expect("list tool calls");
    assert_eq!(calls.len(), 2);
    assert!(calls[1].is_error);
    assert!(calls[1].message_id.is_none());
    assert!(calls[1].result.is_none());
    assert!(calls[1].duration_ms.is_none());
}

#[test]
fn tool_call_list_preserves_insertion_order_for_same_turn_calls() {
    let db = Database::open_in_memory().expect("in-memory database opens");
    db.insert_project(&test_project()).expect("insert project");
    let session = test_session("proj-001", None);
    db.insert_session(&session).expect("insert session");

    let created_at = Utc::now();
    let first = ToolCallRecord {
        id: "zz-first-inserted".to_string(),
        session_id: session.id,
        message_id: None,
        tool_name: "subagent".to_string(),
        arguments: serde_json::json!({ "task": "first" }),
        result: None,
        is_error: false,
        duration_ms: None,
        created_at,
    };
    let second = ToolCallRecord {
        id: "aa-second-inserted".to_string(),
        arguments: serde_json::json!({ "task": "second" }),
        ..first.clone()
    };
    db.insert_tool_call(&first).expect("insert first tool call");
    db.insert_tool_call(&second)
        .expect("insert second tool call");

    let calls = db
        .list_tool_calls(&session.id)
        .expect("list tool calls for session");
    let ids: Vec<&str> = calls.iter().map(|call| call.id.as_str()).collect();
    assert_eq!(ids, vec!["zz-first-inserted", "aa-second-inserted"]);
}

// ---------------------------------------------------------------------------
// Overseer runs
// ---------------------------------------------------------------------------

#[test]
fn test_overseer_run_persistence() {
    let db = Database::open_in_memory().expect("in-memory database opens");
    db.insert_project(&test_project()).expect("insert project");
    let session = test_session("proj-001", None);
    db.insert_session(&session).expect("insert session");

    let run = OverseerRunRecord {
        id: "or-001".to_string(),
        session_id: session.id,
        recipe: "watcher".to_string(),
        trigger: "message_count:30".to_string(),
        messages_digested: 30,
        thinking: Some("The session looks stalled on the edit step.".to_string()),
        action_taken: "send_message (poke)".to_string(),
        tool_calls: vec![ToolCall {
            id: "tc-watch".to_string(),
            name: "send_message".to_string(),
            arguments: serde_json::json!({ "message": "are you stuck?" }),
        }],
        duration_ms: 1_250,
        created_at: Utc::now(),
    };
    db.insert_overseer_run(&run).expect("insert overseer run");

    // Filter by session.
    let by_session = db
        .list_overseer_runs(Some(&session.id), None)
        .expect("list overseer runs by session");
    assert_eq!(by_session.len(), 1);
    let got = &by_session[0];
    assert_eq!(got.id, "or-001");
    assert_eq!(got.session_id, session.id);
    assert_eq!(got.recipe, "watcher");
    assert_eq!(got.trigger, "message_count:30");
    assert_eq!(got.messages_digested, 30);
    assert_eq!(got.action_taken, "send_message (poke)");
    assert_eq!(
        got.tool_calls,
        vec![ToolCall {
            id: "tc-watch".to_string(),
            name: "send_message".to_string(),
            arguments: serde_json::json!({ "message": "are you stuck?" }),
        }]
    );
    assert_eq!(got.duration_ms, 1_250);

    // Other session returns nothing.
    let other = SessionId::new();
    let empty = db
        .list_overseer_runs(Some(&other), None)
        .expect("list overseer runs for other session");
    assert!(empty.is_empty());

    // No session filter returns everything.
    let all = db
        .list_overseer_runs(None, None)
        .expect("list all overseer runs");
    assert_eq!(all.len(), 1);

    // Limit truncates newest first.
    let run2 = OverseerRunRecord {
        id: "or-002".to_string(),
        created_at: run.created_at + Duration::seconds(1),
        ..run.clone()
    };
    db.insert_overseer_run(&run2)
        .expect("insert second overseer run");
    let limited = db
        .list_overseer_runs(None, Some(1))
        .expect("list overseer runs limited");
    assert_eq!(limited.len(), 1);
    assert_eq!(limited[0].id, "or-002"); // newest first
}

// ---------------------------------------------------------------------------
// Foreign key cascade: project deletion deletes sessions and everything
// owned by them
// ---------------------------------------------------------------------------

#[test]
fn test_foreign_key_cascade_deletes_project_tree() {
    let db = Database::open_in_memory().expect("in-memory database opens");
    let project = test_project();
    db.insert_project(&project).expect("insert project");

    // Foreign keys are enforced: a session for a missing project is rejected.
    let orphan = test_session("no-such-project", None);
    let err = db
        .insert_session(&orphan)
        .expect_err("session without project should fail");
    assert!(matches!(err, ServerError::Sqlite(_)));

    let session = test_session("proj-001", None);
    let session_id = session.id;
    db.insert_session(&session).expect("insert session");

    let message = Message::user(session.id, "hello");
    db.insert_message(&message).expect("insert message");

    let call = ToolCallRecord {
        id: "tc-001".to_string(),
        session_id: session.id,
        message_id: Some(message.id),
        tool_name: "grep".to_string(),
        arguments: serde_json::json!({ "pattern": "todo" }),
        result: None,
        is_error: false,
        duration_ms: None,
        created_at: Utc::now(),
    };
    db.insert_tool_call(&call).expect("insert tool call");

    let run = OverseerRunRecord {
        id: "or-001".to_string(),
        session_id,
        recipe: "compact".to_string(),
        trigger: "post_compaction".to_string(),
        messages_digested: 5,
        thinking: None,
        action_taken: "none (on track)".to_string(),
        tool_calls: vec![],
        duration_ms: 100,
        created_at: Utc::now(),
    };
    db.insert_overseer_run(&run).expect("insert overseer run");

    // Sanity: the whole tree exists before deletion.
    assert!(db.get_session(&session_id).expect("get session").is_some());
    assert_eq!(
        db.list_messages(&session_id).expect("list messages").len(),
        1
    );
    assert_eq!(
        db.list_tool_calls(&session_id)
            .expect("list tool calls")
            .len(),
        1
    );
    assert_eq!(
        db.list_overseer_runs(Some(&session_id), None)
            .expect("list overseer runs")
            .len(),
        1
    );

    // Delete the project: sessions, messages, tool calls, and overseer
    // runs cascade away (ON DELETE CASCADE on every session-owned table).
    db.delete_project(&project.id).expect("delete project");
    assert!(
        db.get_project_by_id(&project.id)
            .expect("get project")
            .is_none()
    );
    assert!(db.get_session(&session_id).expect("get session").is_none());
    assert!(
        db.list_messages(&session_id)
            .expect("list messages")
            .is_empty()
    );
    assert!(
        db.list_tool_calls(&session_id)
            .expect("list tool calls")
            .is_empty()
    );
    assert!(
        db.list_overseer_runs(Some(&session_id), None)
            .expect("list overseer runs")
            .is_empty()
    );

    // Deleting an unknown project fails.
    let err = db
        .delete_project("no-such-project")
        .expect_err("deleting unknown project should fail");
    assert!(matches!(err, ServerError::NotFoundProject(_)));
}
