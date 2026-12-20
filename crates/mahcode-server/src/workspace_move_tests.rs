use chrono::Utc;

use mahcode_core::{Session, SessionId, SessionStatus};

use crate::db::Database;
use crate::db_workspaces::{NewWorkspace, WorkspaceKind, WorkspaceSetupState};

fn seed_project_and_workspaces(db: &Database) -> (String, String, String) {
    let conn = db.lock();
    conn.execute(
        "INSERT INTO projects (id, path, name, created_at) VALUES ('p1', '/repo/one', 'one', 1)",
        [],
    )
    .expect("p1");
    conn.execute(
        "INSERT INTO projects (id, path, name, created_at) VALUES ('p2', '/repo/two', 'two', 1)",
        [],
    )
    .expect("p2");
    drop(conn);

    let w1 = db.ensure_primary_workspace("p1").expect("w1");
    let w2 = db
        .insert_workspace(&NewWorkspace {
            project_id: "p1",
            path: "/wt/p1-feature",
            kind: WorkspaceKind::Managed,
            name: "p1-feature",
            display_name: None,
            base_ref: Some("main"),
            parent_workspace_id: Some(&w1.id),
            created_by_session_id: None,
            note: "",
            setup_state: WorkspaceSetupState::Ok,
            sort_order: None,
        })
        .expect("w2");
    let w_other = db.ensure_primary_workspace("p2").expect("w_other");
    (w1.id, w2.id, w_other.id)
}

#[test]
fn assign_and_read_back_session_workspace_id() {
    let db = Database::open_in_memory().expect("db");
    let (w1, w2, _other) = seed_project_and_workspaces(&db);

    let now = Utc::now();
    let sid = SessionId::new();
    let session = Session {
        id: sid,
        project_id: "p1".to_string(),
        parent_session_id: None,
        agent: "coder".to_string(),
        title: Some("Move me".to_string()),
        status: SessionStatus::Idle,
        messages: Vec::new(),
        created_at: now,
        updated_at: now,
    };
    db.insert_session(&session).expect("insert");

    let initial = db.get_session(&sid).expect("get").expect("present");
    assert_eq!(initial.workspace_id.as_deref(), Some(w1.as_str()));

    db.assign_session_to_workspace(&sid, &w2).expect("move");
    db.update_session_working_dir(&sid, Some("/wt/p1-feature"))
        .expect("cwd");

    let moved = db.get_session(&sid).expect("get moved").expect("present");
    assert_eq!(moved.workspace_id.as_deref(), Some(w2.as_str()));
    assert_eq!(moved.working_dir.as_deref(), Some("/wt/p1-feature"));
}
