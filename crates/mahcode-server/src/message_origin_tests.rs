//! Tests for origin stamping of background subagent task messages and the
//! plain-message JSON shape.

use chrono::Utc;
use mahcode_core::{Message, Session, SessionId};

use crate::db::{Database, ProjectRecord};

fn project(db: &Database) {
    db.insert_project(&ProjectRecord {
        id: "p".into(),
        path: "/tmp/p".into(),
        name: "p".into(),
        created_at: Utc::now(),
    })
    .unwrap();
}

#[test]
fn background_subagent_task_message_is_stamped_with_the_parent() {
    let db = Database::open_in_memory().unwrap();
    project(&db);
    let parent = db.insert_session(&Session::new("coder", "p", None)).unwrap();
    db.update_session_title(&parent, Some("Parent".into())).unwrap();
    let child = Session::new("reviewer", "p", Some(parent));
    db.store_background_child_session_with_prompt(&child, None, "review it")
        .unwrap();
    let message = &db.list_messages(&child.id).unwrap()[0];
    assert_eq!(db.get_message_origin(message.id).unwrap(), Some(parent));
    let mut body = serde_json::to_value(db.list_messages(&child.id).unwrap()).unwrap();
    crate::message_origin::annotate_message_origins(&db, child.id, &mut body).unwrap();
    assert_eq!(body[0]["origin_title"], "Parent");
}

#[test]
fn unregistered_message_has_null_origin_and_pending_is_consumed_once() {
    let db = Database::open_in_memory().unwrap();
    project(&db);
    let a = db.insert_session(&Session::new("coder", "p", None)).unwrap();
    let b: SessionId = db.insert_session(&Session::new("coder", "p", None)).unwrap();
    let stamped = Message::user(a, "x");
    crate::message_origin::register_pending_origin(stamped.id, b);
    db.insert_message(&stamped).unwrap();
    assert_eq!(db.get_message_origin(stamped.id).unwrap(), Some(b));
    let plain = Message::user(a, "y");
    db.insert_message(&plain).unwrap();
    assert_eq!(db.get_message_origin(plain.id).unwrap(), None);
}
