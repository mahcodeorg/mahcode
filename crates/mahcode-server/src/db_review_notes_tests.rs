use rusqlite::params;

use crate::db::Database;
use crate::db_migrations_review::migrate_review_notes;
use crate::db_review_notes::{NewReviewNote, ReviewNotePatch, ReviewNoteScope};
use crate::db_workspaces::{NewWorkspace, WorkspaceKind, WorkspaceSetupState};

fn open_db_with_workspace() -> (Database, String) {
    let db = Database::open_in_memory().expect("open in-memory db");
    {
        let conn = db.lock();
        conn.execute(
            "INSERT INTO projects (id, path, name, created_at) VALUES ('p1', '/repo/demo', 'demo', 1700000000)",
            [],
        )
        .expect("seed project");
    }
    let ws = db
        .insert_workspace(&NewWorkspace {
            project_id: "p1",
            path: "/repo/demo",
            kind: WorkspaceKind::Primary,
            name: "demo",
            display_name: None,
            base_ref: Some("main"),
            parent_workspace_id: None,
            created_by_session_id: None,
            note: "",
            setup_state: WorkspaceSetupState::None,
            sort_order: None,
        })
        .expect("seed workspace");
    (db, ws.id)
}

#[test]
fn migrate_review_notes_is_idempotent() {
    let (db, _) = open_db_with_workspace();
    let conn = db.lock();
    migrate_review_notes(&conn).expect("idempotent re-migrate");
}

#[test]
fn create_list_unsent_first_update_clears_sent_at_and_delete() {
    let (db, ws_id) = open_db_with_workspace();

    let n1 = db
        .create_review_note(&NewReviewNote {
            workspace_id: &ws_id,
            path: "src/a.rs",
            start_line: Some(10),
            line: 15,
            scope: ReviewNoteScope::Unstaged,
            body: "first note",
        })
        .expect("create n1");
    let n2 = db
        .create_review_note(&NewReviewNote {
            workspace_id: &ws_id,
            path: "src/b.rs",
            start_line: None,
            line: 42,
            scope: ReviewNoteScope::Staged,
            body: "second note",
        })
        .expect("create n2");

    // Mark n1 sent; n2 (unsent) should now sort before n1 (sent).
    let marked = db
        .mark_review_notes_sent(&ws_id, std::slice::from_ref(&n1.id), "2026-12-20T21:00:00.000Z")
        .expect("mark sent");
    assert_eq!(marked, 1);

    let listed = db.list_review_notes(&ws_id).expect("list");
    assert_eq!(listed.len(), 2);
    assert_eq!(listed[0].id, n2.id);
    assert!(listed[0].sent_at.is_none());
    assert_eq!(listed[1].id, n1.id);
    assert_eq!(listed[1].sent_at.as_deref(), Some("2026-12-20T21:00:00.000Z"));

    // Updating n1 clears sent_at.
    let updated = db
        .update_review_note(
            &n1.id,
            &ReviewNotePatch {
                body: Some("edited note"),
                start_line: Some(None),
                line: Some(20),
            },
        )
        .expect("update")
        .expect("found");
    assert_eq!(updated.body, "edited note");
    assert_eq!(updated.start_line, None);
    assert_eq!(updated.line, 20);
    assert!(updated.sent_at.is_none());

    // Delete n2.
    assert!(db.delete_review_note(&n2.id).expect("delete"));
    assert!(!db.delete_review_note(&n2.id).expect("delete missing"));
    assert!(db.get_review_note(&n2.id).expect("get").is_none());

    // Cascade delete when workspace is removed.
    {
        let conn = db.lock();
        conn.execute("DELETE FROM workspaces WHERE id = ?1", params![ws_id])
            .expect("delete ws");
    }
    assert!(db.get_review_note(&n1.id).expect("get n1").is_none());
}
