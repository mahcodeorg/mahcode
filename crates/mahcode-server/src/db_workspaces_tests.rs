use chrono::Utc;
use rusqlite::{Connection, params};

use mahcode_core::SessionId;

use crate::db::Database;
use crate::db_workspaces::{
    NewWorkspace, WorkspaceKind, WorkspacePatch, WorkspaceSetupState, migrate_workspaces,
};

fn open_test_db() -> Database {
    Database::open_in_memory().expect("open in-memory db")
}

fn seed_project(db: &Database, id: &str, path: &str) {
    let conn = db.lock();
    conn.execute(
        "INSERT INTO projects (id, path, name, created_at) VALUES (?1, ?2, ?3, 1700000000)",
        params![id, path, id],
    )
    .expect("seed project");
}

fn seed_session(db: &Database, id: SessionId, project_id: &str, working_dir: Option<&str>) {
    let conn = db.lock();
    conn.execute(
        "INSERT INTO sessions (id, project_id, agent, status, working_dir, created_at, updated_at) \
         VALUES (?1, ?2, 'coder', 'idle', ?3, 1700000000, 1700000000)",
        params![id.0, project_id, working_dir],
    )
    .expect("seed session");
}

#[test]
fn migrate_adds_columns_and_is_idempotent() {
    let db = open_test_db();
    let conn = db.lock();
    // Calling migrate_workspaces a second time must succeed without error.
    migrate_workspaces(&conn).expect("idempotent re-migrate");

    let has_col = |table: &str, col: &str| -> bool {
        let mut stmt = conn
            .prepare(&format!("PRAGMA table_info({table})"))
            .expect("pragma");
        stmt.query_map([], |row| row.get::<_, String>(1))
            .expect("query")
            .any(|name| name.expect("col") == col)
    };

    for col in ["icon", "sort_order", "base_ref", "setup_script", "hidden_at"] {
        assert!(has_col("projects", col), "missing projects.{col}");
    }
    assert!(has_col("sessions", "workspace_id"));
    assert!(has_col("sessions", "last_read_at"));
}

#[test]
fn backfill_assigns_primary_and_managed_workspaces() {
    let conn = Connection::open_in_memory().expect("conn");
    conn.execute_batch(
        "PRAGMA foreign_keys = ON;
         CREATE TABLE projects (id TEXT PRIMARY KEY, path TEXT NOT NULL UNIQUE, name TEXT NOT NULL, created_at INTEGER NOT NULL);
         CREATE TABLE sessions (id TEXT PRIMARY KEY, project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
             agent TEXT NOT NULL, status TEXT NOT NULL, working_dir TEXT, created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL);",
    )
    .expect("base schema");

    let s_primary = SessionId::new();
    let s_same = SessionId::new();
    let s_wt = SessionId::new();

    conn.execute(
        "INSERT INTO projects VALUES ('p1', '/repo/mahcode', 'mahcode', 1)",
        [],
    )
    .expect("project");
    conn.execute(
        "INSERT INTO sessions VALUES (?1, 'p1', 'coder', 'idle', NULL, 1, 1)",
        params![s_primary.to_string()],
    )
    .expect("s1");
    conn.execute(
        "INSERT INTO sessions VALUES (?1, 'p1', 'coder', 'idle', '/repo/mahcode', 1, 1)",
        params![s_same.to_string()],
    )
    .expect("s2");
    conn.execute(
        "INSERT INTO sessions VALUES (?1, 'p1', 'coder', 'idle', '/data/worktrees/p1/calm-river', 1, 1)",
        params![s_wt.to_string()],
    )
    .expect("s3");

    migrate_workspaces(&conn).expect("migrate");

    let ws_primary: String = conn
        .query_row(
            "SELECT workspace_id FROM sessions WHERE id = ?1",
            params![s_primary.to_string()],
            |r| r.get(0),
        )
        .expect("s1 ws");
    let ws_same: String = conn
        .query_row(
            "SELECT workspace_id FROM sessions WHERE id = ?1",
            params![s_same.to_string()],
            |r| r.get(0),
        )
        .expect("s2 ws");
    let ws_wt: String = conn
        .query_row(
            "SELECT workspace_id FROM sessions WHERE id = ?1",
            params![s_wt.to_string()],
            |r| r.get(0),
        )
        .expect("s3 ws");

    assert_eq!(ws_primary, ws_same);
    assert_ne!(ws_primary, ws_wt);

    let kind: String = conn
        .query_row(
            "SELECT kind FROM workspaces WHERE id = ?1",
            params![ws_primary],
            |r| r.get(0),
        )
        .expect("primary kind");
    assert_eq!(kind, "primary");

    let wt_kind: String = conn
        .query_row(
            "SELECT kind FROM workspaces WHERE id = ?1",
            params![ws_wt],
            |r| r.get(0),
        )
        .expect("wt kind");
    assert_eq!(wt_kind, "managed");
}

#[test]
fn crud_filtering_detach_and_read_at() {
    let db = open_test_db();
    seed_project(&db, "p1", "/repo/mahcode");

    let primary = db.ensure_primary_workspace("p1").expect("primary");
    assert_eq!(primary.kind, WorkspaceKind::Primary);
    // Repeated call returns the same primary workspace.
    assert_eq!(
        db.ensure_primary_workspace("p1").expect("primary again").id,
        primary.id
    );

    let managed = db
        .insert_workspace(&NewWorkspace {
            project_id: "p1",
            path: "/wt/calm-river",
            kind: WorkspaceKind::Managed,
            name: "calm-river",
            display_name: None,
            base_ref: Some("origin/main"),
            parent_workspace_id: Some(&primary.id),
            created_by_session_id: None,
            note: "initial",
            setup_state: WorkspaceSetupState::Running,
            sort_order: Some(1),
        })
        .expect("insert managed");

    let _external = db
        .insert_workspace(&NewWorkspace {
            project_id: "p1",
            path: "/wt/ext-branch",
            kind: WorkspaceKind::External,
            name: "ext-branch",
            display_name: None,
            base_ref: None,
            parent_workspace_id: None,
            created_by_session_id: None,
            note: "",
            setup_state: WorkspaceSetupState::None,
            sort_order: None,
        })
        .expect("insert external");

    assert_eq!(
        db.list_workspaces("p1", false, false).expect("list").len(),
        2
    );
    assert_eq!(
        db.list_workspaces("p1", true, false).expect("list ext").len(),
        3
    );

    let updated = db
        .update_workspace(
            &managed.id,
            &WorkspacePatch {
                display_name: Some(Some("Fix CI")),
                note: Some("updated"),
                archived_at: Some(Some("2026-12-20T20:00:00Z")),
                setup_state: Some(WorkspaceSetupState::Ok),
                ..Default::default()
            },
        )
        .expect("update")
        .expect("present");
    assert_eq!(updated.display_name.as_deref(), Some("Fix CI"));
    assert_eq!(updated.note, "updated");
    assert_eq!(updated.setup_state, WorkspaceSetupState::Ok);

    assert_eq!(
        db.list_workspaces("p1", false, false).expect("no archived").len(),
        1
    );
    assert_eq!(
        db.list_workspaces("p1", false, true).expect("with archived").len(),
        2
    );

    let sid = SessionId::new();
    seed_session(&db, sid, "p1", Some("/wt/calm-river"));
    db.lock()
        .execute(
            "UPDATE sessions SET workspace_id = ?1 WHERE id = ?2",
            params![managed.id, sid.0],
        )
        .expect("attach session");

    assert!(
        db.delete_workspace_row(&managed.id, Some(&primary.id))
            .expect("delete")
    );
    assert!(db.get_workspace(&managed.id).expect("get").is_none());

    let detached: String = db
        .lock()
        .query_row(
            "SELECT workspace_id FROM sessions WHERE id = ?1",
            params![sid.0],
            |r| r.get(0),
        )
        .expect("detached ws");
    assert_eq!(detached, primary.id);

    let now = Utc::now();
    assert!(db.set_session_read_at(sid, Some(now)).expect("set read"));
    let read_at: Option<String> = db
        .lock()
        .query_row(
            "SELECT last_read_at FROM sessions WHERE id = ?1",
            params![sid.0],
            |r| r.get(0),
        )
        .expect("read_at");
    assert!(read_at.is_some());
}

#[test]
fn backfill_handles_blob_uuid_session_ids() {
    let conn = Connection::open_in_memory().expect("conn");
    conn.execute_batch(
        "PRAGMA foreign_keys = ON;
         CREATE TABLE projects (id TEXT PRIMARY KEY, path TEXT NOT NULL UNIQUE, name TEXT NOT NULL, created_at INTEGER NOT NULL);
         CREATE TABLE sessions (id TEXT PRIMARY KEY, project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
             agent TEXT NOT NULL, status TEXT NOT NULL, working_dir TEXT, created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL);",
    )
    .expect("base schema");

    let s_blob = SessionId::new();
    conn.execute(
        "INSERT INTO projects VALUES ('p1', '/repo/mahcode', 'mahcode', 1)",
        [],
    )
    .expect("project");
    conn.execute(
        "INSERT INTO sessions VALUES (?1, 'p1', 'coder', 'idle', NULL, 1, 1)",
        params![s_blob.0],
    )
    .expect("s_blob");

    migrate_workspaces(&conn).expect("migrate");

    let ws_id: Option<String> = conn
        .query_row(
            "SELECT workspace_id FROM sessions WHERE id = ?1",
            params![s_blob.0],
            |r| r.get(0),
        )
        .expect("s_blob ws");
    assert!(ws_id.is_some());
}

#[test]
fn insert_session_assigns_primary_workspace_organically() {
    let db = open_test_db();
    seed_project(&db, "p-org", "/repo/organic");
    let now = Utc::now();
    let sid = SessionId::new();
    let session = mahcode_core::Session {
        id: sid,
        project_id: "p-org".to_string(),
        parent_session_id: None,
        agent: "coder".to_string(),
        title: Some("Organic".to_string()),
        status: mahcode_core::SessionStatus::Idle,
        messages: Vec::new(),
        created_at: now,
        updated_at: now,
    };
    db.insert_session(&session).expect("insert session");

    let primary = db.ensure_primary_workspace("p-org").expect("primary");
    let ws_id: Option<String> = db
        .lock()
        .query_row(
            "SELECT workspace_id FROM sessions WHERE id = ?1",
            params![sid.0],
            |r| r.get(0),
        )
        .expect("query ws_id");
    assert_eq!(ws_id.as_deref(), Some(primary.id.as_str()));
}
