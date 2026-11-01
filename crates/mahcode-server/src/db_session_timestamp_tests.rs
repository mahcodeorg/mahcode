use chrono::{DateTime, Utc};

use super::*;

#[test]
fn session_creation_timestamps_keep_microseconds_and_read_legacy_seconds() {
    let db = Database::open_in_memory().expect("in-memory database opens");
    let project = ProjectRecord {
        id: "session-time-project".into(),
        path: "/tmp/session-time-project".into(),
        name: "session-time-project".into(),
        created_at: Utc::now(),
    };
    db.insert_project(&project).expect("insert project");
    let precise_created_at = DateTime::parse_from_rfc3339("2025-01-01T00:00:00.123456Z")
        .expect("timestamp parses")
        .with_timezone(&Utc);
    let session = Session {
        created_at: precise_created_at,
        ..Session::new("coder", &project.id, None)
    };
    db.insert_session(&session).expect("insert precise session");

    let raw_created_at: i64 = db
        .conn
        .lock()
        .expect("database mutex poisoned")
        .query_row(
            "SELECT created_at FROM sessions WHERE id = ?1",
            rusqlite::params![session.id.0],
            |row| row.get(0),
        )
        .expect("read raw session creation timestamp");
    assert_eq!(raw_created_at, precise_created_at.timestamp_micros());
    assert_eq!(
        db.get_session(&session.id).unwrap().unwrap().created_at,
        precise_created_at
    );
    assert_eq!(
        db.list_sessions(Some(&project.id)).unwrap()[0].created_at,
        precise_created_at
    );

    let legacy_seconds = precise_created_at.timestamp();
    db.conn
        .lock()
        .expect("database mutex poisoned")
        .execute(
            "UPDATE sessions SET created_at = ?1 WHERE id = ?2",
            rusqlite::params![legacy_seconds, session.id.0],
        )
        .expect("store legacy seconds timestamp");
    let legacy_datetime =
        DateTime::from_timestamp(legacy_seconds, 0).expect("legacy timestamp is valid");
    assert_eq!(
        db.get_session(&session.id).unwrap().unwrap().created_at,
        legacy_datetime
    );
    assert_eq!(
        db.list_sessions(Some(&project.id)).unwrap()[0].created_at,
        legacy_datetime
    );
}

#[test]
fn session_equal_timestamps_keep_microsecond_precision() {
    let db = Database::open_in_memory().unwrap();
    let project = ProjectRecord {
        id: "equal-session-time-project".into(),
        path: "/tmp/equal-session-time-project".into(),
        name: "equal-session-time-project".into(),
        created_at: Utc::now(),
    };
    db.insert_project(&project).unwrap();
    let timestamp = DateTime::parse_from_rfc3339("2025-01-01T00:00:00.123456Z")
        .unwrap()
        .with_timezone(&Utc);
    let session = Session {
        created_at: timestamp,
        updated_at: timestamp,
        ..Session::new("coder", &project.id, None)
    };
    db.insert_session(&session).unwrap();
    let stored = db.get_session(&session.id).unwrap().unwrap();
    assert_eq!(stored.created_at, timestamp);
    assert_eq!(stored.updated_at, timestamp);
}

#[test]
fn status_timestamp_changes_only_for_status_updates() {
    let db = Database::open_in_memory().unwrap();
    let project = ProjectRecord {
        id: "status-time-project".into(),
        path: "/tmp/status-time-project".into(),
        name: "status-time-project".into(),
        created_at: Utc::now(),
    };
    db.insert_project(&project).unwrap();
    let session = Session::new("coder", &project.id, None);
    db.insert_session(&session).unwrap();
    assert!(
        db.get_session(&session.id)
            .unwrap()
            .unwrap()
            .status_changed_at
            .is_none()
    );
    db.update_session_status(&session.id, SessionStatus::Running)
        .unwrap();
    let running = db
        .get_session(&session.id)
        .unwrap()
        .unwrap()
        .status_changed_at
        .unwrap();
    db.update_session_selected_model(&session.id, Some("model"))
        .unwrap();
    assert_eq!(
        db.get_session(&session.id)
            .unwrap()
            .unwrap()
            .status_changed_at,
        Some(running)
    );
    db.update_session_status(&session.id, SessionStatus::Idle)
        .unwrap();
    assert!(
        db.get_session(&session.id)
            .unwrap()
            .unwrap()
            .status_changed_at
            .unwrap()
            >= running
    );
}
