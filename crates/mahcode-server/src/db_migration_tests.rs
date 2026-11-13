//! Legacy database migration regressions.

use super::*;
use rusqlite::params;
use tempfile::tempdir;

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
             selected_model TEXT,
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
        "INSERT INTO sessions (id, project_id, parent_session_id, agent, title, status, selected_model, created_at, updated_at)
         VALUES (?1, ?2, NULL, ?3, NULL, ?4, ?5, ?6, ?7)",
        params![legacy_session_id.0, "legacy-project", "Code", "idle", "openai/legacy-model", 1_i64, 1_i64],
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
    assert_eq!(
        session.selected_model.as_deref(),
        Some("openai/legacy-model")
    );
    assert_eq!(
        session.model_selected_at.as_ref(),
        Some(&session.updated_at)
    );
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
fn opening_legacy_database_adds_pin_and_archive_columns() {
    let temp_dir = tempdir().expect("temporary directory is created");
    let path = temp_dir.path().join("legacy-flags.sqlite");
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
             updated_at INTEGER NOT NULL,
             status_changed_at INTEGER
         );",
    )
    .expect("legacy schema is created");
    let session_id = SessionId::new();
    conn.execute(
        "INSERT INTO projects (id, path, name, created_at) VALUES ('p', '/tmp/flags', 'flags', 1)",
        [],
    )
    .expect("legacy project inserts");
    conn.execute(
        "INSERT INTO sessions (id, project_id, agent, status, created_at, updated_at)
         VALUES (?1, 'p', 'Code', 'idle', 1, 1)",
        params![session_id.0],
    )
    .expect("legacy session inserts");
    drop(conn);

    let db = Database::open(&path).expect("legacy database migrates");
    for column in ["pinned_at", "archived_at", "ttl_seconds"] {
        let present: bool = db
            .conn
            .lock()
            .unwrap()
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM pragma_table_info('sessions') WHERE name = ?1)",
                [column],
                |row| row.get(0),
            )
            .unwrap();
        assert!(present, "{column} column is added");
    }
    let session = db.get_session(&session_id).unwrap().unwrap();
    assert!(session.pinned_at.is_none() && session.archived_at.is_none());
    assert_eq!(session.ttl_seconds, None, "legacy sessions never expire");
    db.set_session_ttl(&session_id, Some(3600))
        .expect("ttl update after migration");
    let flags = db
        .update_session_flags(&session_id, Some(true), Some(true))
        .expect("flags update after migration");
    assert!(flags.pinned_at.is_some() && flags.archived_at.is_some());
    drop(db);

    // Re-opening is idempotent and keeps the stored values.
    let reopened = Database::open(&path).expect("migrated database reopens");
    let session = reopened.get_session(&session_id).unwrap().unwrap();
    assert_eq!(session.pinned_at, flags.pinned_at);
    assert_eq!(session.archived_at, flags.archived_at);
    assert_eq!(session.ttl_seconds, Some(3600));
}
