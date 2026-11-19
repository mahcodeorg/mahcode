use chrono::Utc;
use mahcode_core::{Message, Session};

use crate::Database;
use crate::db::ProjectRecord;

#[test]
fn list_messages_page_paginates_oldest_first_with_before_cursor() {
    let db = Database::open_in_memory().unwrap();
    let project = ProjectRecord {
        id: "p1".into(),
        path: "/tmp/p1".into(),
        name: "p1".into(),
        created_at: Utc::now(),
    };
    db.insert_project(&project).unwrap();
    let session = Session::new("coder", &project.id, None);
    db.insert_session(&session).unwrap();

    let mut ids = Vec::new();
    for i in 0..5 {
        let msg = Message::user(session.id, format!("msg-{i}"));
        ids.push(msg.id);
        db.insert_message(&msg).unwrap();
    }

    let (latest, has_more) = db.list_messages_page(&session.id, 2, None).unwrap();
    assert!(has_more);
    assert_eq!(latest.iter().map(|m| m.content.as_str()).collect::<Vec<_>>(), vec!["msg-3", "msg-4"]);

    let (prev, has_more_prev) = db.list_messages_page(&session.id, 2, Some(&latest[0].id)).unwrap();
    assert!(has_more_prev);
    assert_eq!(prev.iter().map(|m| m.content.as_str()).collect::<Vec<_>>(), vec!["msg-1", "msg-2"]);

    let (first, has_more_first) = db.list_messages_page(&session.id, 2, Some(&prev[0].id)).unwrap();
    assert!(!has_more_first);
    assert_eq!(first.iter().map(|m| m.content.as_str()).collect::<Vec<_>>(), vec!["msg-0"]);
}
