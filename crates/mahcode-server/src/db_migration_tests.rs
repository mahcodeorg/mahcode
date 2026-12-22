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
fn legacy_prefixed_inference_session_id_migrates_to_engine_binding() {
    let temp_dir = tempdir().expect("temporary directory is created");
    let path = temp_dir.path().join("legacy-engine-binding.sqlite");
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
             inference_session_id TEXT,
             external_model TEXT,
             external_synced_at INTEGER,
             created_at INTEGER NOT NULL,
             updated_at INTEGER NOT NULL,
             status_changed_at INTEGER
         );",
    )
    .expect("legacy schema is created");
    let session_id = SessionId::new();
    let conv_uuid = uuid::Uuid::new_v4().to_string();
    let synced_ts = Utc::now().timestamp_micros();
    conn.execute(
        "INSERT INTO projects (id, path, name, created_at) VALUES ('p', '/tmp/ext', 'ext', 1)",
        [],
    )
    .expect("legacy project inserts");
    conn.execute(
        "INSERT INTO sessions (id, project_id, agent, status, inference_session_id, external_model, external_synced_at, created_at, updated_at)
         VALUES (?1, 'p', 'antigravity', 'idle', ?2, ?3, ?4, 1, 1)",
        params![
            session_id.0,
            format!("agy:{conv_uuid}"),
            "antigravity/gemini-pro",
            synced_ts
        ],
    )
    .expect("legacy session inserts");
    drop(conn);

    let db = Database::open(&path).expect("legacy database migrates");
    let record = db.get_session(&session_id).unwrap().unwrap();
    let native_id = record
        .inference_session_id
        .as_deref()
        .expect("native inference_session_id is populated");
    assert_native_inference_session_id(native_id);
    assert!(!native_id.starts_with("agy:"));

    let binding_count: i64 = db
        .conn
        .lock()
        .unwrap()
        .query_row(
            "SELECT COUNT(*) FROM session_engine_bindings WHERE session_id = ?1",
            params![session_id.0],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(binding_count, 1);

    let binding = db
        .engine_binding(&session_id, "antigravity")
        .unwrap()
        .expect("antigravity binding created");
    assert_eq!(binding.conversation_id, conv_uuid);
    assert_eq!(binding.model.as_deref(), Some("antigravity/gemini-pro"));
    assert_eq!(
        binding.synced_at.map(|t| t.timestamp_micros()),
        Some(synced_ts)
    );
    drop(db);

    // Reopening is idempotent and preserves both the binding and the clean native id.
    let reopened = Database::open(&path).expect("migrated database reopens");
    assert_eq!(
        reopened
            .get_session(&session_id)
            .unwrap()
            .unwrap()
            .inference_session_id
            .as_deref(),
        Some(native_id)
    );
    assert_eq!(
        reopened.engine_binding(&session_id, "antigravity").unwrap(),
        Some(binding)
    );
}

#[test]
fn legacy_database_adds_last_engine_and_round_trips() {
    let temp_dir = tempdir().expect("temporary directory is created");
    let path = temp_dir.path().join("legacy-last-engine.sqlite");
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
    let session_id = SessionId::new();
    conn.execute(
        "INSERT INTO projects (id, path, name, created_at) VALUES ('p', '/tmp/le', 'le', 1)",
        [],
    )
    .unwrap();
    conn.execute(
        "INSERT INTO sessions (id, project_id, agent, status, created_at, updated_at)
         VALUES (?1, 'p', 'Code', 'idle', 1, 1)",
        params![session_id.0],
    )
    .unwrap();
    drop(conn);

    let db = Database::open(&path).expect("legacy database migrates");
    assert_eq!(db.get_session(&session_id).unwrap().unwrap().last_engine, None);
    db.set_last_engine(&session_id, "codex").unwrap();
    assert_eq!(
        db.get_session(&session_id)
            .unwrap()
            .unwrap()
            .last_engine
            .as_deref(),
        Some("codex")
    );
    assert_eq!(
        db.get_session(&session_id)
            .unwrap()
            .unwrap()
            .migration_strategy,
        None
    );
    for (strategy, expected) in [
        (mahcode_core::MigrationStrategy::AsIs, "as_is"),
        (mahcode_core::MigrationStrategy::Summarize, "summarize"),
        (mahcode_core::MigrationStrategy::Fresh, "fresh"),
    ] {
        db.set_migration_strategy(&session_id, Some(strategy)).unwrap();
        assert_eq!(
            db.get_session(&session_id)
                .unwrap()
                .unwrap()
                .migration_strategy
                .as_deref(),
            Some(expected)
        );
    }
    db.set_migration_strategy(&session_id, None).unwrap();
    assert_eq!(
        db.get_session(&session_id)
            .unwrap()
            .unwrap()
            .migration_strategy,
        None
    );
    db.set_migration_summary_model(&session_id, Some("wirellm/main"))
        .unwrap();
    assert_eq!(
        db.get_session(&session_id)
            .unwrap()
            .unwrap()
            .migration_summary_model
            .as_deref(),
        Some("wirellm/main")
    );
    db.set_migration_summary_model(&session_id, None).unwrap();
    assert_eq!(
        db.get_session(&session_id)
            .unwrap()
            .unwrap()
            .migration_summary_model,
        None
    );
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

#[test]
fn legacy_database_adds_owner_session_id_and_deletes_owner_cleanly() {
    let temp_dir = tempdir().expect("temporary directory is created");
    let path = temp_dir.path().join("legacy-owner.sqlite");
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
    let owner_id = SessionId::new();
    let attached_id = SessionId::new();
    conn.execute(
        "INSERT INTO projects (id, path, name, created_at) VALUES ('p', '/tmp/owner', 'owner', 1)",
        [],
    )
    .unwrap();
    for id in [owner_id, attached_id] {
        conn.execute(
            "INSERT INTO sessions (id, project_id, agent, status, created_at, updated_at)
             VALUES (?1, 'p', 'Code', 'idle', 1, 1)",
            params![id.0],
        )
        .unwrap();
    }
    drop(conn);

    let db = Database::open(&path).expect("legacy database migrates");
    let has_index: bool = db
        .conn
        .lock()
        .unwrap()
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type = 'index' AND name = 'idx_sessions_owner')",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert!(has_index, "idx_sessions_owner index must be created");

    db.set_session_owner(&attached_id, Some(&owner_id)).unwrap();
    assert_eq!(
        db.get_session(&attached_id).unwrap().unwrap().owner_session_id,
        Some(owner_id)
    );

    db.delete_session(&owner_id).unwrap();
    let attached = db
        .get_session(&attached_id)
        .unwrap()
        .expect("attached session must survive owner deletion");
    assert_eq!(
        attached.owner_session_id, None,
        "deleting owner must clear owner_session_id via ON DELETE SET NULL"
    );
}

#[test]
fn database_creates_session_fk_indexes_for_project_deletion() {
    let temp_dir = tempdir().expect("temporary directory is created");
    let path = temp_dir.path().join("fk-indexes.sqlite");
    let db = Database::open(&path).expect("database opens and migrates");
    let conn = db.conn.lock().unwrap();
    for index in [
        "idx_provider_charges_session",
        "idx_workspaces_created_by_session",
    ] {
        let exists: bool = conn
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type = 'index' AND name = ?1)",
                [index],
                |row| row.get(0),
            )
            .expect("index query succeeds");
        assert!(exists, "{index} index must exist");
    }
    drop(conn);
    drop(db);

    // Reopening must remain idempotent.
    let reopened = Database::open(&path).expect("database reopens");
    let conn = reopened.conn.lock().unwrap();
    for index in [
        "idx_provider_charges_session",
        "idx_workspaces_created_by_session",
    ] {
        let exists: bool = conn
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type = 'index' AND name = ?1)",
                [index],
                |row| row.get(0),
            )
            .expect("index query succeeds");
        assert!(exists, "{index} index must remain after reopen");
    }
}
