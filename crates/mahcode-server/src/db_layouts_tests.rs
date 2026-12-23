use serde_json::json;

use crate::db::Database;
use crate::db_layouts::{LAYOUT_MAX_BYTES, UI_STATE_PREF_KEY, validate_layout_json};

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
    assert_eq!(initial.prefs["sidebar"]["view"], "projects");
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

fn put_prefs(db: &Database, rev: u64, patch: serde_json::Value) -> Result<(), String> {
    match db.put_ui_state(rev, &json!({ "prefs": patch })) {
        Ok(_) => Ok(()),
        Err(crate::error::ServerError::BadRequest(m)) => Err(m),
        Err(e) => panic!("unexpected: {e}"),
    }
}

#[test]
fn ui_state_patch_validates_keys_and_types() {
    let db = Database::open_in_memory().expect("db");
    assert!(put_prefs(&db, 0, json!({"sidebar": {"sort": "recent", "collapsed": ["project:a"]}})).is_ok());
    assert!(put_prefs(&db, 1, json!({"panels": {"sidebar_width": 320, "right_panel_tab": "notes"}})).is_ok());
    assert!(put_prefs(&db, 2, json!({"sidebar": {"view": "bots"}})).is_ok());
    assert_eq!(db.get_ui_state().expect("get view").prefs["sidebar"]["view"], "bots");
    for bad in [
        json!({"sidebar": {"view": "bogus"}}),
        json!({"sidebar": {"view": 123}}),
        json!({"sidebar": {"sort": "bogus"}}),
        json!({"sidebar": {"show_models": "yes"}}),
        json!({"sidebar": {"unknown_key": 1}}),
        json!({"sidebar": {"collapsed": [1]}}),
        json!({"sidebar": "x"}),
        json!({"panels": {"sidebar_width": -1}}),
        json!({"panels": {"sidebar_width": 1e9}}),
        json!({"panels": {"sidebar_width": 3.5}}),
    ] {
        assert!(put_prefs(&db, 3, bad.clone()).is_err(), "accepted {bad}");
    }
    assert_eq!(db.get_ui_state().expect("get").revision, 3);
}

#[test]
fn ui_state_patch_rejects_oversized_documents() {
    let db = Database::open_in_memory().expect("db");
    let big: Vec<String> = (0..150).map(|i| format!("{i}{}", "x".repeat(250))).collect();
    assert!(put_prefs(&db, 0, json!({"sidebar": {"collapsed": big.clone()}})).is_ok());
    let err = put_prefs(&db, 1, json!({"panels": {"status_bar_hidden": big}})).unwrap_err();
    assert!(err.contains("exceeds"), "{err}");
}

#[test]
fn ui_state_pinned_tabs_persist_reorder_and_validate() {
    let db = Database::open_in_memory().expect("db");
    assert!(db.get_ui_state().expect("get").pinned_tabs.is_empty());

    // Older rows saved without pinned_tabs deserialize cleanly with an empty list.
    db.set_preference(
        crate::db_layouts::UI_STATE_PREF_KEY,
        r#"{"revision":3,"prefs":{"sidebar":{},"panels":{}},"active_workspace_id":"ws-old"}"#,
    )
    .expect("seed legacy row");
    let legacy = db.get_ui_state().expect("read legacy");
    assert_eq!(legacy.revision, 3);
    assert!(legacy.pinned_tabs.is_empty());

    // Persist ordered pinned tabs including extensible panel kinds.
    let saved = db
        .put_ui_state(
            3,
            &json!({
                "pinned_tabs": [
                    {
                        "id": "pt-1",
                        "kind": "session",
                        "ref": "sess-1",
                        "title": "Main",
                        "workspace_id": "ws-1",
                        "project_id": "p-1"
                    },
                    {
                        "id": "pt-2",
                        "kind": "memories",
                        "ref": "memories",
                        "title": "Memories"
                    },
                    {
                        "id": "pt-3",
                        "kind": "automations",
                        "ref": "automations",
                        "title": "Automations"
                    }
                ]
            }),
        )
        .expect("put pinned")
        .expect("accepted");
    assert_eq!(saved.revision, 4);
    assert_eq!(saved.pinned_tabs.len(), 3);
    assert_eq!(saved.pinned_tabs[0].id, "pt-1");
    assert_eq!(saved.pinned_tabs[1].kind, "memories");
    assert_eq!(saved.pinned_tabs[2].kind, "automations");

    // Reorder preserves exact order and leaves other ui_state fields intact.
    let reordered = db
        .put_ui_state(
            4,
            &json!({
                "pinned_tabs": [
                    { "id": "pt-3", "kind": "automations", "ref": "automations", "title": "Automations" },
                    { "id": "pt-1", "kind": "session", "ref": "sess-1", "title": "Main", "workspace_id": "ws-1", "project_id": "p-1" }
                ]
            }),
        )
        .expect("put reorder")
        .expect("accepted");
    assert_eq!(reordered.revision, 5);
    assert_eq!(reordered.active_workspace_id.as_deref(), Some("ws-old"));
    assert_eq!(
        reordered.pinned_tabs.iter().map(|t| t.id.as_str()).collect::<Vec<_>>(),
        vec!["pt-3", "pt-1"]
    );

    // Updating unrelated prefs leaves pinned_tabs unchanged.
    let prefs_only = db
        .put_ui_state(5, &json!({ "prefs": { "sidebar": { "show_models": false } } }))
        .expect("put prefs")
        .expect("accepted");
    assert_eq!(prefs_only.pinned_tabs, reordered.pinned_tabs);

    // Reject invalid pinned_tabs payloads.
    let too_many: Vec<_> = (0..=crate::db_layouts::PINNED_TABS_MAX_ITEMS)
        .map(|i| json!({ "id": format!("id-{i}"), "kind": "session", "ref": format!("s-{i}") }))
        .collect();
    for bad in [
        json!("not-an-array"),
        json!([{ "id": "", "kind": "session", "ref": "s1" }]),
        json!([{ "id": "a", "kind": "bogus", "ref": "s1" }]),
        json!([{ "id": "a", "kind": "session", "ref": "" }]),
        json!([{ "id": "a", "kind": "session", "ref": "s1", "extra": true }]),
        json!([
            { "id": "dup", "kind": "session", "ref": "s1" },
            { "id": "dup", "kind": "session", "ref": "s2" }
        ]),
        json!([
            { "id": "a", "kind": "session", "ref": "same" },
            { "id": "b", "kind": "session", "ref": "same" }
        ]),
        json!(too_many),
    ] {
        assert!(
            db.put_ui_state(6, &json!({ "pinned_tabs": bad.clone() })).is_err(),
            "accepted invalid pinned_tabs: {bad}"
        );
    }
    assert_eq!(db.get_ui_state().expect("unchanged").revision, 6);
}

#[test]
fn ui_state_usage_prefs_default_merge_and_validate() {
    let db = Database::open_in_memory().expect("db");
    let initial = db.get_ui_state().expect("get initial");
    assert_eq!(initial.prefs["usage"]["mode"], "used");
    assert_eq!(initial.prefs["usage"]["hidden"], json!([]));
    assert_eq!(
        initial.prefs["usage"]["order"],
        json!(["claude", "codex", "antigravity", "opencode-go"])
    );

    let updated = db
        .put_ui_state(
            0,
            &json!({
                "prefs": {
                    "usage": {
                        "mode": "left",
                        "hidden": ["opencode-go"]
                    }
                }
            }),
        )
        .expect("put")
        .expect("accepted");
    assert_eq!(updated.revision, 1);
    assert_eq!(updated.prefs["usage"]["mode"], "left");
    assert_eq!(updated.prefs["usage"]["hidden"], json!(["opencode-go"]));
    assert_eq!(
        updated.prefs["usage"]["order"],
        json!(["claude", "codex", "antigravity", "opencode-go"])
    );

    for bad in [
        json!({"usage": {"mode": "invalid"}}),
        json!({"usage": {"mode": 123}}),
        json!({"usage": {"hidden": "claude"}}),
        json!({"usage": {"order": [1]}}),
        json!({"usage": {"unknown": true}}),
        json!({"usage": "x"}),
    ] {
        assert!(put_prefs(&db, 1, bad.clone()).is_err(), "accepted {bad}");
    }
    assert_eq!(db.get_ui_state().expect("get").revision, 1);
}

#[test]
fn bot_order_persists_and_rejects_bad_lists() {
    let db = Database::open_in_memory().expect("db");
    assert!(db.get_ui_state().unwrap().bot_order.is_empty());

    let saved = db
        .put_ui_state(0, &json!({"bot_order": ["b", "a"]}))
        .unwrap()
        .unwrap();
    assert_eq!(saved.bot_order, ["b", "a"]);

    // Another client still on revision 0 is told to rebase.
    let conflict = db
        .put_ui_state(0, &json!({"bot_order": ["a", "b"]}))
        .unwrap()
        .unwrap_err();
    assert_eq!(conflict.bot_order, ["b", "a"]);

    for bad in [json!("a"), json!(["a", "a"]), json!([""]), json!([1])] {
        assert!(db.put_ui_state(1, &json!({"bot_order": bad})).is_err());
    }
    // Other patches leave the order alone.
    let next = db
        .put_ui_state(1, &json!({"active_workspace_id": "w"}))
        .unwrap()
        .unwrap();
    assert_eq!(next.bot_order, ["b", "a"]);
}

#[test]
fn stored_and_sent_smart_sort_becomes_manual() {
    let db = Database::open_in_memory().expect("db");
    assert_eq!(db.get_ui_state().expect("state").prefs["sidebar"]["sort"], "manual");

    let sent = db
        .put_ui_state(0, &json!({"prefs": {"sidebar": {"sort": "smart"}}}))
        .expect("put")
        .expect("saved");
    assert_eq!(sent.prefs["sidebar"]["sort"], "manual");

    let mut old = sent;
    old.prefs["sidebar"]["sort"] = json!("smart");
    db.set_preference(UI_STATE_PREF_KEY, &serde_json::to_string(&old).expect("json"))
        .expect("store");
    assert_eq!(db.get_ui_state().expect("state").prefs["sidebar"]["sort"], "manual");
}
