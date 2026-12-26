use mahcode_core::{SessionId, SessionStatus};
use rusqlite::params;

use crate::db::{Database, SessionRecord};
use crate::db_migrations_permissions::{
    DEFAULT_PERMISSION_MODE_KEY, PermissionMode, migrate_permissions,
    resolve_effective_permission_mode, supported_permission_modes,
};

fn seed_session(db: &Database, id: SessionId, selected_model: Option<&str>, last_engine: Option<&str>) {
    let conn = db.lock();
    conn.execute(
        "INSERT INTO projects (id, path, name, created_at) VALUES ('p1', '/tmp/p1', 'p1', 1700000000) \
         ON CONFLICT(id) DO NOTHING",
        [],
    )
    .expect("seed project");
    conn.execute(
        "INSERT INTO sessions (id, project_id, agent, status, selected_model, last_engine, created_at, updated_at) \
         VALUES (?1, 'p1', 'coder', 'idle', ?2, ?3, 1700000000, 1700000000)",
        params![id.0, selected_model, last_engine],
    )
    .expect("seed session");
}

#[test]
fn migrate_permissions_adds_nullable_column_and_is_idempotent() {
    let db = Database::open_in_memory().expect("open db");
    let conn = db.lock();

    // Calling migrate_permissions a second time on an already-migrated DB must succeed.
    migrate_permissions(&conn).expect("idempotent re-migrate");

    let mut stmt = conn.prepare("PRAGMA table_info(sessions)").expect("pragma");
    let col = stmt
        .query_map([], |row| {
            Ok((
                row.get::<_, String>(1)?,
                row.get::<_, Option<String>>(4)?,
            ))
        })
        .expect("query")
        .filter_map(Result::ok)
        .find(|(name, _)| name == "permission_mode");

    assert_eq!(col, Some(("permission_mode".to_string(), None)));
}

#[test]
fn default_permission_mode_defaults_to_full_access_and_roundtrips() {
    let db = Database::open_in_memory().expect("open db");
    assert_eq!(
        db.get_default_permission_mode().expect("default"),
        PermissionMode::FullAccess
    );

    db.set_default_permission_mode(PermissionMode::AcceptEdits)
        .expect("set default");
    assert_eq!(
        db.get_default_permission_mode().expect("read back"),
        PermissionMode::AcceptEdits
    );
    assert_eq!(
        db.get_preference(DEFAULT_PERMISSION_MODE_KEY).expect("pref"),
        Some("accept-edits".to_string())
    );
}

#[test]
fn session_permission_mode_null_inherits_default_and_roundtrips() {
    let db = Database::open_in_memory().expect("open db");
    let sid = SessionId::new();
    seed_session(&db, sid, None, Some("native"));

    let session = db.get_session(&sid).expect("get").expect("exists");
    assert_eq!(session.permission_mode, None);
    assert_eq!(
        resolve_effective_permission_mode(&session, db.get_default_permission_mode().unwrap()),
        PermissionMode::FullAccess
    );

    // Changing app default updates effective mode when session.permission_mode is NULL.
    db.set_default_permission_mode(PermissionMode::Ask).unwrap();
    assert_eq!(
        resolve_effective_permission_mode(&session, db.get_default_permission_mode().unwrap()),
        PermissionMode::Ask
    );

    // Explicit session override wins over default, and None resets to inherit.
    db.set_session_permission_mode(&sid, Some(PermissionMode::AcceptEdits))
        .unwrap();
    let updated = db.get_session(&sid).unwrap().unwrap();
    assert_eq!(updated.permission_mode, Some(PermissionMode::AcceptEdits));
    assert_eq!(
        resolve_effective_permission_mode(&updated, db.get_default_permission_mode().unwrap()),
        PermissionMode::AcceptEdits
    );

    db.set_session_permission_mode(&sid, None).unwrap();
    assert_eq!(db.get_session_permission_mode(&sid).unwrap(), None);
}

#[test]
fn supported_permission_modes_by_engine() {
    let base = SessionRecord {
        id: SessionId::new(),
        project_id: "p1".into(),
        parent_session_id: None,
        agent: "coder".into(),
        title: None,
        status: SessionStatus::Idle,
        selected_model: None,
        model_selected_at: None,
        last_outcome: None,
        inference_session_id: None,
        created_at: chrono::Utc::now(),
        updated_at: chrono::Utc::now(),
        status_changed_at: None,
        pinned_at: None,
        archived_at: None,
        ttl_seconds: None,
        automation_id: None,
        external_model: None,
        external_synced_at: None,
        working_dir: None,
        last_engine: None,
        migration_strategy: None,
        migration_summary_model: None,
        owner_session_id: None,
        hidden: false,
        permission_mode: None,
        workspace_id: None,
        last_read_at: None,
        unread: false,
        attention: None,
        quota_blocked: None,
    };

    let mut native = base.clone();
    native.selected_model = Some("anthropic/claude-sonnet-4".into());
    assert_eq!(
        supported_permission_modes(&native),
        vec![
            PermissionMode::Ask,
            PermissionMode::AcceptEdits,
            PermissionMode::FullAccess,
        ]
    );

    let mut claude = base.clone();
    claude.selected_model = Some("claude-code/sonnet".into());
    assert_eq!(
        supported_permission_modes(&claude),
        vec![
            PermissionMode::Ask,
            PermissionMode::AcceptEdits,
            PermissionMode::FullAccess,
        ]
    );

    let mut codex_model = base.clone();
    codex_model.selected_model = Some("codex/gpt-5".into());
    assert_eq!(
        supported_permission_modes(&codex_model),
        vec![PermissionMode::AcceptEdits, PermissionMode::FullAccess]
    );

    let mut codex_last = base;
    codex_last.last_engine = Some("codex".into());
    assert_eq!(
        supported_permission_modes(&codex_last),
        vec![PermissionMode::AcceptEdits, PermissionMode::FullAccess]
    );
}

#[test]
fn permission_mode_serde_matches_wire_contract() {
    assert_eq!(
        serde_json::to_string(&PermissionMode::Ask).unwrap(),
        "\"ask\""
    );
    assert_eq!(
        serde_json::to_string(&PermissionMode::AcceptEdits).unwrap(),
        "\"accept-edits\""
    );
    assert_eq!(
        serde_json::to_string(&PermissionMode::FullAccess).unwrap(),
        "\"full-access\""
    );
}
