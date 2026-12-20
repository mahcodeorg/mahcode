//! Tests for `db_message_origin` schema migration and persistence helpers.

use chrono::Utc;
use mahcode_core::{Message, MessageId, Role, Session, SessionId};

use crate::db::{Database, ProjectRecord};
use crate::db_message_origin::migrate_message_origin;

fn seed_project(db: &Database, id: &str, path: &str) {
    db.insert_project(&ProjectRecord {
        id: id.to_string(),
        path: path.to_string(),
        name: id.to_string(),
        created_at: Utc::now(),
    })
    .expect("insert project");
}

fn seed_session(db: &Database, project_id: &str, agent: &str) -> SessionId {
    let session = Session::new(agent, project_id, None);
    db.insert_session(&session).expect("insert session")
}

fn seed_message(db: &Database, session_id: SessionId, content: &str) -> MessageId {
    let message = Message {
        id: MessageId::new(),
        session_id,
        role: Role::User,
        content: content.to_string(),
        thinking: None,
        tool_calls: Vec::new(),
        tool_results: Vec::new(),
        token_usage: None,
        created_at: Utc::now(),
    };
    db.insert_message(&message).expect("insert message")
}

#[test]
fn migrate_message_origin_is_idempotent() {
    let db = Database::open_in_memory().expect("open in-memory db");
    let conn = db.lock();
    migrate_message_origin(&conn).expect("first explicit migration");
    migrate_message_origin(&conn).expect("second explicit migration");
    let count: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM pragma_table_info('messages') WHERE name = 'origin_session_id'",
            [],
            |row| row.get(0),
        )
        .expect("count column");
    assert_eq!(count, 1);
}

#[test]
fn set_and_get_message_origin_round_trip() {
    let db = Database::open_in_memory().expect("open in-memory db");
    seed_project(&db, "origin-test", "/tmp/origin-test");
    let target_session = seed_session(&db, "origin-test", "coder");
    let origin_session = seed_session(&db, "origin-test", "manager");
    let message_id = seed_message(&db, target_session, "hello from origin");

    assert_eq!(
        db.get_message_origin(message_id).expect("get unset"),
        None
    );

    let missing_id = MessageId::new();
    assert!(
        !db.set_message_origin(missing_id, origin_session)
            .expect("set missing")
    );
    assert_eq!(
        db.get_message_origin(missing_id).expect("get missing"),
        None
    );

    assert!(
        db.set_message_origin(message_id, origin_session)
            .expect("set origin")
    );
    assert_eq!(
        db.get_message_origin(message_id).expect("get origin"),
        Some(origin_session)
    );
}

#[test]
fn list_message_origins_for_session_returns_only_non_null_session_rows() {
    let db = Database::open_in_memory().expect("open in-memory db");
    seed_project(&db, "origin-list-test", "/tmp/origin-list-test");
    let session_a = seed_session(&db, "origin-list-test", "coder");
    let session_b = seed_session(&db, "origin-list-test", "reviewer");
    let origin_1 = seed_session(&db, "origin-list-test", "manager");
    let origin_2 = seed_session(&db, "origin-list-test", "planner");

    let msg_a1 = seed_message(&db, session_a, "from origin 1");
    let _msg_a_plain = seed_message(&db, session_a, "local message");
    let msg_a2 = seed_message(&db, session_a, "from origin 2");
    let msg_b1 = seed_message(&db, session_b, "other session message");

    db.set_message_origin(msg_a1, origin_1).expect("set a1");
    db.set_message_origin(msg_a2, origin_2).expect("set a2");
    db.set_message_origin(msg_b1, origin_1).expect("set b1");

    let origins_a = db
        .list_message_origins_for_session(session_a)
        .expect("list origins for session_a");
    assert_eq!(origins_a.len(), 2);
    assert_eq!(origins_a.get(&msg_a1), Some(&origin_1));
    assert_eq!(origins_a.get(&msg_a2), Some(&origin_2));

    let origins_b = db
        .list_message_origins_for_session(session_b)
        .expect("list origins for session_b");
    assert_eq!(origins_b.len(), 1);
    assert_eq!(origins_b.get(&msg_b1), Some(&origin_1));
}
