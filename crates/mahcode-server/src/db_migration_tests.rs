//! Legacy database migration regressions.

use super::*;
use rusqlite::params;
use tempfile::tempdir;

#[test]
fn opening_legacy_database_migrates_and_persists_inference_session_id() {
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
    let inference_session_id = session
        .inference_session_id
        .expect("legacy sessions receive an inference session ID during migration");
    assert_native_inference_session_id(&inference_session_id);
    drop(db);

    let reopened = Database::open(&path).expect("legacy database reopens");
    assert_eq!(
        reopened
            .get_session(&session_id)
            .unwrap()
            .unwrap()
            .inference_session_id
            .as_deref(),
        Some(inference_session_id.as_str()),
        "migration must preserve the backfilled value on subsequent opens"
    );
}

#[test]
fn opening_legacy_database_adds_external_identity_columns() {
    let temp_dir = tempdir().expect("temporary directory is created");
    let path = temp_dir.path().join("legacy-external.sqlite");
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
        "INSERT INTO projects (id, path, name, created_at) VALUES ('p', '/tmp/ext', 'ext', 1)",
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
    for column in ["external_model", "external_synced_at"] {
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
    let record = db.get_session(&session_id).unwrap().unwrap();
    assert!(record.external_model.is_none() && record.external_synced_at.is_none());
    assert_eq!(db.external_identity_for(&session_id).unwrap(), None);

    db.establish_external_identity(&session_id, "claude-code/opus")
        .expect("identity stamps");
    let identity = db
        .external_identity_for(&session_id)
        .unwrap()
        .expect("identity is readable");
    assert_eq!(identity.0, "claude-code/opus");
    drop(db);

    let reopened = Database::open(&path).expect("migrated database reopens");
    let identity = reopened
        .external_identity_for(&session_id)
        .unwrap()
        .expect("stamped identity survives reopen");
    assert_eq!(identity.0, "claude-code/opus");
}

#[test]
fn touch_external_sync_only_moves_forward() {
    let temp_dir = tempdir().expect("temporary directory is created");
    let db = Database::open(temp_dir.path().join("touch.sqlite")).expect("database opens");
    db.insert_project(&ProjectRecord { id: "p".into(), path: "/tmp/touch".into(), name: "touch".into(), created_at: Utc::now() })
        .expect("project inserts");
    let session_id = db.insert_session(&mahcode_core::Session::new("Code", "p", None)).expect("session inserts");
    let synced = |db: &Database| db.get_session(&session_id).unwrap().unwrap().external_synced_at;
    let t1 = Utc::now() - chrono::Duration::minutes(10);
    let t2 = t1 + chrono::Duration::minutes(5);

    // Legacy NULL: the first touch sets it.
    db.touch_external_sync(&session_id, t2).unwrap();
    assert_eq!(synced(&db).map(|t| t.timestamp_micros()), Some(t2.timestamp_micros()));
    // An older engine message never moves the sync point back.
    db.touch_external_sync(&session_id, t1).unwrap();
    assert_eq!(synced(&db).map(|t| t.timestamp_micros()), Some(t2.timestamp_micros()));
    // A newer one moves it forward, without touching the stored model.
    let t3 = t2 + chrono::Duration::minutes(1);
    db.touch_external_sync(&session_id, t3).unwrap();
    let record = db.get_session(&session_id).unwrap().unwrap();
    assert_eq!(record.external_synced_at.map(|t| t.timestamp_micros()), Some(t3.timestamp_micros()));
    assert!(record.external_model.is_none());
}

fn assert_native_inference_session_id(id: &str) {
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

#[test]
fn opening_legacy_database_renames_opencode_session_id_column() {
    let temp_dir = tempdir().expect("temporary directory is created");
    let path = temp_dir.path().join("legacy-rename.sqlite");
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
             opencode_session_id TEXT,
             created_at INTEGER NOT NULL,
             updated_at INTEGER NOT NULL
         );",
    )
    .expect("legacy schema is created");
    let legacy_session_id = SessionId::new();
    let legacy_identity = mahcode_core::inference_session_id();
    conn.execute(
        "INSERT INTO projects (id, path, name, created_at) VALUES ('p', '/tmp/legacy-rename', 'rename', 1)",
        [],
    )
    .expect("legacy project inserts");
    conn.execute(
        "INSERT INTO sessions (id, project_id, agent, status, opencode_session_id, created_at, updated_at)
         VALUES (?1, 'p', 'Code', 'idle', ?2, 1, 1)",
        params![legacy_session_id.0, legacy_identity],
    )
    .expect("legacy session inserts");
    drop(conn);

    let db = Database::open(&path).expect("legacy database migrates");
    let legacy_column_present: bool = db
        .conn
        .lock()
        .unwrap()
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM pragma_table_info('sessions') WHERE name = 'opencode_session_id')",
            [],
            |row| row.get(0),
        )
        .expect("column lookup succeeds");
    assert!(
        !legacy_column_present,
        "the legacy column must be renamed, not duplicated"
    );
    let session = db
        .get_session(&legacy_session_id)
        .expect("migrated session lookup succeeds")
        .expect("legacy session remains available");
    assert_eq!(
        session.inference_session_id.as_deref(),
        Some(legacy_identity.as_str()),
        "the stored identity must survive the column rename"
    );
}
