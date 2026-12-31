use super::fixtures::*;
use mahcode_app::{
    model::{api::Client, servers::Server, source::Source},
    ui::sidebar::{
        session_dialogs::{
            BULK_DELETE_DIALOG_KEY, DELETE_DIALOG_KEY, MOVE_DIALOG_KEY, RENAME_DIALOG_KEY,
        },
        session_menu::MENU_KEY,
    },
};
use rune::{Key, Modifier, Mods, PhysicalInput, PhysicalKeyCode, TouchPhase};

#[test]
fn harness_clicks_every_menu_entry_and_dialog_and_records_requests() {
    let s1_renamed = serde_json::json!({
        "id": "s1",
        "title": "Alpha Renamed",
        "project_id": "p1",
        "workspace_id": "w1",
        "status": "idle"
    })
    .to_string();
    let s1_moved = serde_json::json!({
        "id": "s1",
        "title": "Alpha Renamed",
        "project_id": "p1",
        "workspace_id": "w2",
        "status": "idle"
    })
    .to_string();
    let s1_pinned = serde_json::json!({
        "id": "s1",
        "title": "Alpha Renamed",
        "project_id": "p1",
        "workspace_id": "w2",
        "pinned_at": "2026-12-30T12:00:00Z",
        "status": "idle"
    })
    .to_string();
    let s2_archived = serde_json::json!({
        "id": "s2",
        "title": "Beta",
        "project_id": "p1",
        "workspace_id": "w1",
        "archived_at": "2026-12-30T12:05:00Z",
        "status": "idle"
    })
    .to_string();
    let s_fork = serde_json::json!({
        "id": "s-fork",
        "title": "Alpha Renamed (fork)",
        "project_id": "p1",
        "workspace_id": "w2",
        "status": "idle"
    })
    .to_string();

    let server = FixtureServer::start(vec![
        (200, s1_renamed),
        (200, s1_moved),
        (200, s1_pinned),
        (200, "{}".into()),
        (200, s_fork),
        // Opening the fork reads its workspace layout, branch, permission modes, messages and processes.
        (200, "null".into()),
        (200, "{}".into()),
        (200, "{}".into()),
        (200, r#"{"messages":[]}"#.into()),
        (200, "[]".into()),
        (200, s2_archived),
        (200, "{}".into()),
    ]);
    let source = Source::Daemon(Client::new(&server.base_url));
    let (state, rx) = setup_state(
        vec![session("s1", "Alpha", "w1"), session("s2", "Beta", "w1")],
        two_workspaces(),
        &server.base_url,
    );
    let mut rt = harness(state, WIDE);

    // 1. Rename via dialog Save button
    right_click(&mut rt, "sess-s1");
    click(&mut rt, "sess-menu-item-rename");
    assert!(rt.presented(RENAME_DIALOG_KEY).is_some());
    assert_eq!(rt.presented_focus_key(), Some("rename-session-input"));
    rt.update(|st, _| {
        if let Some(mahcode_app::ui::sidebar::session_dialogs::SessionDialog::Rename {
            title,
            ..
        }) = &mut st.sidebar.session_dialog
        {
            **title = rune::TextEdit::new("Alpha Renamed");
        }
    });
    settle(&mut rt);
    click(&mut rt, "rename-session-save");
    pump_requests(&mut rt, &rx, &source);

    // 2. Move to workspace via dialog row click
    right_click(&mut rt, "sess-s1");
    click(&mut rt, "sess-menu-item-move");
    assert!(rt.presented(MOVE_DIALOG_KEY).is_some());
    click(&mut rt, "move-ws-w2");
    pump_requests(&mut rt, &rx, &source);

    // 3. Pin
    right_click(&mut rt, "sess-s1");
    click(&mut rt, "sess-menu-item-pin");
    pump_requests(&mut rt, &rx, &source);

    // 4. Mark as unread
    right_click(&mut rt, "sess-s1");
    click(&mut rt, "sess-menu-item-read");
    pump_requests(&mut rt, &rx, &source);

    let clipboard = rune::clipboard::memory();
    rt.use_clipboard(&clipboard);
    let resume = format!("mahcode tui --session s1 --address {}", server.base_url);
    for (key, expected) in [
        ("sess-menu-item-copy-name", "Alpha Renamed"),
        ("sess-menu-item-copy-id", "s1"),
        ("sess-menu-item-copy-resume", resume.as_str()),
    ] {
        right_click(&mut rt, "sess-s1");
        click(&mut rt, key);
        assert_eq!(
            clipboard.text().as_deref().map(String::as_str),
            Some(expected),
            "{key}"
        );
        pump_requests(&mut rt, &rx, &source);
    }

    // 5. Fork
    right_click(&mut rt, "sess-s1");
    click(&mut rt, "sess-menu-item-fork");
    pump_requests(&mut rt, &rx, &source);
    assert!(rt.state.overview.store.session("s-fork").is_some());

    // 6. Archive (s2, since s1 is under w2 worktree now)
    right_click(&mut rt, "sess-s2");
    click(&mut rt, "sess-menu-item-archive");
    pump_requests(&mut rt, &rx, &source);

    // 7. Delete s-fork via confirmation dialog
    right_click(&mut rt, "sess-s-fork");
    click(&mut rt, "sess-menu-item-delete");
    assert!(rt.presented(DELETE_DIALOG_KEY).is_some());
    click(&mut rt, "delete-session-confirm");
    pump_requests(&mut rt, &rx, &source);
    assert!(rt.state.overview.store.session("s-fork").is_none());

    let reqs = server.take_requests();
    let requests: Vec<_> = reqs
        .iter()
        .map(|r| {
            let body = (!r.body.is_empty()).then(|| {
                serde_json::from_str::<serde_json::Value>(&r.body).expect("JSON request body")
            });
            (r.method.as_str(), r.path.as_str(), body)
        })
        .collect();
    use serde_json::json;
    assert_eq!(
        requests,
        [
            (
                "PATCH",
                "/api/sessions/s1",
                Some(json!({"title": "Alpha Renamed"}))
            ),
            (
                "PATCH",
                "/api/sessions/s1",
                Some(json!({"workspace_id": "w2"}))
            ),
            ("PATCH", "/api/sessions/s1", Some(json!({"pinned": true}))),
            ("DELETE", "/api/sessions/s1/read", None),
            ("POST", "/api/sessions/s1/fork", None),
            ("GET", "/api/workspaces/w2/layout", None),
            ("GET", "/api/sessions/s-fork/git", None),
            ("GET", "/api/sessions/s-fork", None),
            // Whether a hand off runs there.
            ("GET", "/api/sessions/s-fork", None),
            ("GET", "/api/sessions/s-fork/messages?limit=60", None),
            ("GET", "/api/sessions/s-fork/processes", None),
            ("PATCH", "/api/sessions/s2", Some(json!({"archived": true}))),
            ("DELETE", "/api/sessions/s-fork", None),
        ]
    );
}

#[test]
fn harness_cmd_and_shift_clicks_and_bulk_delete_cancel_clears_selection() {
    let (state, _rx) = setup_state(
        vec![
            session("s1", "Alpha", "w1"),
            session("s2", "Beta", "w1"),
            session("s3", "Gamma", "w1"),
        ],
        two_workspaces(),
        "http://127.0.0.1:1",
    );
    let mut rt = harness(state, WIDE);

    // Real Cmd+click on s1, then Shift+click on s3.
    rt.set_modifier_keys(true);
    let cmd_mods = Mods {
        cmd: true,
        ..Mods::default()
    };
    rt.physical_key_input_with_modifier(
        PhysicalInput::Key {
            key: PhysicalKeyCode::SuperLeft,
            mods: cmd_mods,
            pressed: true,
            repeat: false,
            text: None,
            consumed_mods: Mods::default(),
        },
        None,
        None,
        Some(Modifier::SuperLeft),
    );
    rt.click("sess-s1");
    rt.physical_key_input_with_modifier(
        PhysicalInput::Key {
            key: PhysicalKeyCode::SuperLeft,
            mods: Mods::default(),
            pressed: false,
            repeat: false,
            text: None,
            consumed_mods: Mods::default(),
        },
        None,
        None,
        Some(Modifier::SuperLeft),
    );
    settle(&mut rt);

    let shift_mods = Mods {
        shift: true,
        ..Mods::default()
    };
    rt.physical_key_input_with_modifier(
        PhysicalInput::Key {
            key: PhysicalKeyCode::ShiftLeft,
            mods: shift_mods,
            pressed: true,
            repeat: false,
            text: None,
            consumed_mods: Mods::default(),
        },
        None,
        None,
        Some(Modifier::ShiftLeft),
    );
    rt.click("sess-s3");
    rt.physical_key_input_with_modifier(
        PhysicalInput::Key {
            key: PhysicalKeyCode::ShiftLeft,
            mods: Mods::default(),
            pressed: false,
            repeat: false,
            text: None,
            consumed_mods: Mods::default(),
        },
        None,
        None,
        Some(Modifier::ShiftLeft),
    );
    settle(&mut rt);

    assert_eq!(rt.state.sidebar.session_selection.selected.len(), 3);
    assert!(rt.presented("session-selection-toolbar").is_some());

    // Open bulk delete dialog and Cancel -> clears selection (web parity).
    click(&mut rt, "bulk-delete-toolbar-btn");
    assert!(rt.presented(BULK_DELETE_DIALOG_KEY).is_some());
    click(&mut rt, "bulk-delete-cancel");
    assert!(rt.presented(BULK_DELETE_DIALOG_KEY).is_none());
    assert!(rt.state.sidebar.session_selection.selected.is_empty());
}

#[test]
fn harness_keyboard_escape_restores_focus_and_enter_does_not_delete() {
    let (state, _rx) = setup_state(
        vec![session("s1", "Alpha", "w1")],
        two_workspaces(),
        "http://127.0.0.1:1",
    );
    let mut rt = harness(state, WIDE);

    right_click(&mut rt, "sess-s1");
    assert!(rt.presented(MENU_KEY).is_some());
    rt.key(key_ev(Key::Down));
    settle(&mut rt);
    rt.key(key_ev(Key::Escape));
    settle(&mut rt);
    assert!(rt.presented(MENU_KEY).is_none());
    assert_eq!(rt.presented_focus_key(), Some("sess-s1"));

    click(&mut rt, "sess-menu-s1");
    assert!(rt.presented(MENU_KEY).is_some());
    rt.key(key_ev(Key::Escape));
    settle(&mut rt);
    assert!(rt.presented(MENU_KEY).is_none());
    assert_eq!(rt.presented_focus_key(), Some("sess-menu-s1"));

    right_click(&mut rt, "sess-s1");
    click(&mut rt, "sess-menu-item-delete");
    assert!(rt.presented(DELETE_DIALOG_KEY).is_some());
    assert_ne!(rt.presented_focus_key(), Some("delete-session-confirm"));
    rt.key(key_ev(Key::Enter));
    settle(&mut rt);
    assert!(rt.state.overview.store.session("s1").is_some());
}

#[test]
fn phone_390_long_press_opens_menu_without_opening_session_or_drag() {
    let (phone_state, _rx) = setup_state(
        vec![session("s1", "Alpha", "w1")],
        vec![two_workspaces().remove(0)],
        "http://127.0.0.1:1",
    );
    let mut prt = harness(phone_state, PHONE);
    prt.update(|st, tx| st.open_drawer(tx));
    settle(&mut prt);
    let (rect, _) = prt.presented("sess-wrap-s1").expect("sess-wrap-s1");
    let (x, y) = (rect[0] + 40.0, rect[1] + rect[3] * 0.5);
    prt.touch(0, TouchPhase::Started, x, y, 0.0);
    for _ in 0..45 {
        prt.frame(1.0 / 60.0);
    }
    prt.touch(0, TouchPhase::Ended, x, y, 0.75);
    settle(&mut prt);
    assert!(prt.presented(MENU_KEY).is_some());
    assert!(prt.presented("sess-menu-item-move").is_none());
    assert_eq!(prt.state.managed_session_id(), None);
}

#[test]
fn copy_resume_command_includes_address_for_named_server() {
    let (mut state, _rx) = setup_state(
        vec![session("s1", "Alpha", "w1")],
        two_workspaces(),
        "My Named Server",
    );
    state.servers.servers.push(Server {
        id: "srv1".into(),
        name: "My Named Server".into(),
        base_url: "http://10.0.0.5:4040".into(),
        ..Default::default()
    });
    state.active_server_id = Some("srv1".into());

    let mem = rune::clipboard::memory();
    let mut rt = harness(state, WIDE);
    rt.use_clipboard(&mem);
    right_click(&mut rt, "sess-s1");
    click(&mut rt, "sess-menu-item-copy-resume");
    assert_eq!(
        mem.text().as_deref().map(String::as_str),
        Some("mahcode tui --session s1 --address http://10.0.0.5:4040")
    );
}

#[test]
fn copy_resume_command_uses_the_saved_relay_machine_address() {
    let (mut state, _rx) = setup_state(
        vec![session("s1", "Alpha", "w1")],
        two_workspaces(),
        "Relay display name",
    );
    state.active_server_id = Some(state.servers.upsert_relay(
        "Fixture machine",
        mahcode_app::model::relay::RelayInfo {
            relay_url: "wss://relay.example.test".into(),
            machine_id: "fixture-machine".into(),
            daemon_key: String::new(),
            device_id: "fixture-device".into(),
        },
        "relay-fixture".into(),
    ));

    let mem = rune::clipboard::memory();
    let mut rt = harness(state, WIDE);
    rt.use_clipboard(&mem);
    right_click(&mut rt, "sess-s1");
    click(&mut rt, "sess-menu-item-copy-resume");
    assert_eq!(
        mem.text().as_deref().map(String::as_str),
        Some(
            "mahcode tui --session s1 --address wss://relay.example.test/v1/connect/fixture-machine"
        )
    );
}

#[test]
fn project_counter_excludes_a_session_pending_deletion() {
    let (state, _rx) = setup_state(
        vec![session("s1", "Alpha", "w1"), session("s2", "Beta", "w1")],
        two_workspaces(),
        "http://127.0.0.1:1",
    );
    let mut rt = harness(state, WIDE);
    let project_count = |rt: &rune::Runtime<mahcode_app::ui::State>| {
        rt.elements()
            .into_iter()
            .filter(|element| element.path.contains("/project:p1-head/"))
            .find_map(|element| element.text?.parse::<usize>().ok())
    };
    assert_eq!(project_count(&rt), Some(2));
    rt.update(|st, _| st.delete_session_now("s1"));
    settle(&mut rt);
    assert!(rt.presented("sess-s1").is_none());
    assert_eq!(
        project_count(&rt),
        Some(1),
        "expected the project count without the hidden row"
    );
}
