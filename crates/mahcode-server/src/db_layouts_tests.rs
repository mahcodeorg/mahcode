use serde_json::json;

use crate::db::Database;
use crate::db_layouts::{LAYOUT_MAX_BYTES, validate_layout_json};

fn sample_layout() -> serde_json::Value {
    json!({
        "tabs": {
            "t1": { "id": "t1", "kind": "session", "ref": "s1", "created_at": 1700000000 }
        },
        "groups": {
            "g1": { "id": "g1", "tab_ids": ["t1"], "active_tab_id": "t1", "mru": ["t1"] }
        },
        "root": { "type": "leaf", "group_id": "g1" },
        "active_group_id": "g1"
    })
}

fn seed_workspace(db: &Database) -> String {
    db.lock()
        .execute(
            "INSERT INTO projects (id, path, name, created_at) VALUES ('p1', '/repo', 'repo', 1)",
            [],
        )
        .expect("project");
    db.ensure_primary_workspace("p1").expect("primary").id
}

#[test]
fn ui_state_defaults_merge_and_conflict() {
    let db = Database::open_in_memory().expect("db");
    let initial = db.get_ui_state().expect("get initial");
    assert_eq!(initial.revision, 0);
    assert_eq!(initial.prefs["sidebar"]["group_by"], "project");
    assert_eq!(initial.active_workspace_id, None);

    let updated = db
        .put_ui_state(
            0,
            &json!({
                "prefs": { "sidebar": { "show_models": false } },
                "active_workspace_id": "ws-1"
            }),
        )
        .expect("put")
        .expect("accepted");
    assert_eq!(updated.revision, 1);
    assert_eq!(updated.prefs["sidebar"]["show_models"], false);
    assert_eq!(updated.prefs["sidebar"]["group_by"], "project");
    assert_eq!(updated.active_workspace_id.as_deref(), Some("ws-1"));

    let conflict = db
        .put_ui_state(0, &json!({ "active_workspace_id": "ws-2" }))
        .expect("put stale")
        .expect_err("must conflict");
    assert_eq!(conflict.revision, 1);
    assert_eq!(conflict.active_workspace_id.as_deref(), Some("ws-1"));

    assert!(
        db.put_ui_state(1, &json!({ "unknown": true })).is_err(),
        "unknown patch key rejected"
    );
}

#[test]
fn workspace_layout_validate_persist_and_conflict() {
    let db = Database::open_in_memory().expect("db");
    let ws_id = seed_workspace(&db);

    let empty = db.get_workspace_layout(&ws_id).expect("empty");
    assert_eq!(empty.revision, 0);
    assert!(empty.layout.is_none());

    let layout = sample_layout();
    let encoded = validate_layout_json(&layout).expect("valid layout");
    let saved = db
        .put_workspace_layout(&ws_id, 0, &encoded, &layout)
        .expect("put")
        .expect("accepted");
    assert_eq!(saved.revision, 1);
    assert_eq!(saved.layout, Some(layout.clone()));

    let conflict = db
        .put_workspace_layout(&ws_id, 0, &encoded, &layout)
        .expect("put stale")
        .expect_err("must conflict");
    assert_eq!(conflict.revision, 1);

    let bad_ratio = json!({
        "tabs": {},
        "groups": {
            "g1": { "id": "g1", "tab_ids": [], "active_tab_id": null, "mru": [] },
            "g2": { "id": "g2", "tab_ids": [], "active_tab_id": null, "mru": [] }
        },
        "root": {
            "type": "split", "dir": "row", "ratio": 0.99,
            "a": { "type": "leaf", "group_id": "g1" },
            "b": { "type": "leaf", "group_id": "g2" }
        },
        "active_group_id": "g1"
    });
    assert!(validate_layout_json(&bad_ratio).is_err());

    let dangling = json!({
        "tabs": {},
        "groups": { "g1": { "id": "g1", "tab_ids": [], "active_tab_id": null, "mru": [] } },
        "root": { "type": "leaf", "group_id": "missing" },
        "active_group_id": "g1"
    });
    assert!(validate_layout_json(&dangling).is_err());

    let huge = json!({
        "tabs": { "t1": { "id": "t1", "kind": "session", "ref": "a".repeat(LAYOUT_MAX_BYTES) } },
        "groups": { "g1": { "id": "g1", "tab_ids": ["t1"], "active_tab_id": "t1", "mru": ["t1"] } },
        "root": { "type": "leaf", "group_id": "g1" },
        "active_group_id": "g1"
    });
    assert!(validate_layout_json(&huge).is_err());
}
