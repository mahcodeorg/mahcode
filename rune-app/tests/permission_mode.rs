//! Permission mode picker tests (PARITY item 15) using Rune's headless runtime and a fixture HTTP server.

use std::time::Duration;

use mahcode_app::model::app_prefs::FontSizePref;
use mahcode_app::model::permissions::PermissionMode;
use mahcode_app::model::servers::{Server, ServerList};
use mahcode_app::model::socket::Incoming;
use mahcode_app::model::types::Bot;
use mahcode_app::model::wire::{Event, ServerMessage};
use mahcode_app::ui::State;
use mahcode_app::ui::permission_picker::{PERMISSION_BTN, PERMISSION_POPOVER};
use rune::Key;
use serde_json::{Value, json};

#[path = "permission_mode/support.rs"]
mod support;
use support::*;

#[test]
fn button_label_no_jump_and_truncates_at_390_large_text() {
    let srv = FixtureServer::start(json!({
        "id": "sess-1",
        "permission_mode": null,
        "effective_permission_mode": "full-access",
        "permission_modes": ["ask", "accept-edits", "full-access"],
    }));
    let mut h = Harness::new(&srv, (390.0, 844.0), true);
    h.rt.update(|s, _| {
        s.app_prefs.font_size = FontSizePref::Large;
        s.bots[0].selected_model = Some("anthropic/claude-sonnet-4".into());
        s.chats.get_mut("sess-1").unwrap().branch =
            Some("an-unusually-long-feature-branch-for-the-greenhouse".into());
    });
    h.rt.frame(1.0 / 60.0);

    let tree = a11y(&h.rt);
    let btn = find_el(&tree, PERMISSION_BTN).expect("permission button");
    assert_eq!(
        btn.get("name").and_then(Value::as_str),
        Some("Permission mode: Default (Full access)")
    );
    let ([x, _, width, btn_h], _) = h.rt.presented(PERMISSION_BTN).unwrap();
    let [send_x, ..] = h.rt.presented("send").unwrap().0;
    let [chevron_x, _, chevron_width, _] = h.rt.presented("permission-mode-chevron").unwrap().0;
    assert!(x + width <= send_x);
    assert!(chevron_x + chevron_width <= x + width);
    assert!((btn_h - 32.0).abs() < 1.0, "expected h=32, got {btn_h}");

    // Composer box height must not jump when permission_modes is removed vs present.
    let box_with = h.rt.presented("composer-box").unwrap().0;
    h.rt.update(|s, _| s.session_permissions.clear());
    h.rt.frame(1.0 / 60.0);
    let tree2 = a11y(&h.rt);
    assert!(find_el(&tree2, PERMISSION_BTN).is_none());
    let box_without = h.rt.presented("composer-box").unwrap().0;
    assert!(
        box_with == box_without,
        "composer jumped: with={box_with:?}, without={box_without:?}"
    );
}

#[test]
fn popover_lists_default_and_only_supported_modes() {
    let srv = FixtureServer::start(json!({
        "id": "sess-1",
        "permission_mode": null,
        "effective_permission_mode": "ask",
        "permission_modes": ["ask", "full-access"],
    }));
    let mut h = Harness::new(&srv, (1200.0, 800.0), true);
    h.rt.click(PERMISSION_BTN);
    h.rt.frame(1.0 / 60.0);

    let tree = a11y(&h.rt);
    let pop = find_el(&tree, PERMISSION_POPOVER).expect("popover open");
    let mut names = Vec::new();
    collect_names(pop, &mut names);
    assert!(names.iter().any(|n| n == "Default (Ask for approval)"));
    assert!(names.iter().any(|n| n == "Inherit workspace/app default"));
    assert!(names.iter().any(|n| n == "Ask for approval"));
    assert!(names.iter().any(|n| n == "Full access"));
    assert!(!names.iter().any(|n| n == "Accept edits"));
}

#[test]
fn the_whole_list_shows_without_scrolling() {
    for mode in [Value::Null, json!("ask"), json!("accept-edits")] {
        the_whole_list_shows_with(&mode);
    }
}

fn the_whole_list_shows_with(mode: &Value) {
    let srv = FixtureServer::start(json!({
        "id": "sess-1",
        "permission_mode": mode,
        "effective_permission_mode": "full-access",
        "permission_modes": ["ask", "accept-edits", "full-access"],
    }));
    for size in [(1200.0, 800.0), (390.0, 844.0), (320.0, 700.0)] {
        for font in [FontSizePref::Default, FontSizePref::Large] {
            let mut h = Harness::new(&srv, size, true);
            h.rt.update(|s, _| s.app_prefs.font_size = font);
            h.rt.frame(1.0 / 60.0);
            h.rt.click(PERMISSION_BTN);
            for _ in 0..30 {
                h.rt.frame(1.0 / 60.0);
            }
            let bottom = |key: &str| {
                let r =
                    h.rt.elements()
                        .iter()
                        .find(|e| e.key.as_deref() == Some(key))
                        .unwrap_or_else(|| panic!("no {key}"))
                        .rect;
                r[1] + r[3]
            };
            let room = bottom(PERMISSION_POPOVER) - bottom("permission-opt-2");
            assert!(
                (6.0..=24.0).contains(&room),
                "{mode} {size:?} {font:?}: {room} under the last option"
            );
        }
    }
}

#[test]
fn hidden_when_empty_or_personal_bot() {
    let srv = FixtureServer::start(json!({
        "id": "sess-1",
        "permission_mode": null,
        "effective_permission_mode": "full-access",
        "permission_modes": [],
    }));
    let mut h = Harness::new(&srv, (1200.0, 800.0), true);
    assert!(find_el(&a11y(&h.rt), PERMISSION_BTN).is_none());

    // Personal bot never shows the picker even if permissions exist.
    h.rt.update(|s, _| {
        s.bots[0].kind = "personal".into();
        s.session_permissions.insert(
            "sess-1".into(),
            serde_json::from_value(json!({
                "permission_mode": null,
                "effective_permission_mode": "full-access",
                "permission_modes": ["ask", "accept-edits", "full-access"]
            }))
            .unwrap(),
        );
    });
    h.rt.frame(1.0 / 60.0);
    assert!(find_el(&a11y(&h.rt), PERMISSION_BTN).is_none());
}

#[test]
fn keyboard_wraps_enter_picks_esc_returns_focus_and_same_sends_nothing() {
    let srv = FixtureServer::start(json!({
        "id": "sess-1",
        "permission_mode": null,
        "effective_permission_mode": "full-access",
        "permission_modes": ["ask", "accept-edits", "full-access"],
    }));
    let mut h = Harness::new(&srv, (1200.0, 800.0), true);
    srv.take_recorded();

    // Open and press Escape -> closes and returns focus to button.
    h.rt.click(PERMISSION_BTN);
    h.rt.frame(1.0 / 60.0);
    assert!(h.rt.state.permission_picker.open);
    h.rt.key(key_event(Key::Escape));
    h.rt.frame(1.0 / 60.0);
    assert!(!h.rt.state.permission_picker.open);
    assert_eq!(h.rt.focused_key().as_deref(), Some(PERMISSION_BTN));

    // Open, press ArrowUp from Default (0) -> wraps to last (3 = Full access), ArrowDown wraps to 0 (Default).
    h.rt.click(PERMISSION_BTN);
    h.rt.frame(1.0 / 60.0);
    h.rt.key(key_event(Key::Up));
    h.rt.frame(1.0 / 60.0);
    assert_eq!(h.rt.state.permission_picker.active, 3);
    h.rt.key(key_event(Key::Down));
    h.rt.frame(1.0 / 60.0);
    assert_eq!(h.rt.state.permission_picker.active, 0);

    // Picking Default (already selected) sends nothing.
    h.rt.click("permission-opt-default");
    h.drain_replies();
    assert!(!h.rt.state.permission_picker.open);
    assert!(srv.take_patches().is_empty());

    // Open, ArrowDown -> Ask (index 1), Enter -> PATCH {"permission_mode":"ask"}.
    h.rt.click(PERMISSION_BTN);
    h.rt.frame(1.0 / 60.0);
    h.rt.key(key_event(Key::Down));
    h.rt.frame(1.0 / 60.0);
    assert_eq!(h.rt.focused_key().as_deref(), Some("permission-opt-0"));
    h.rt.key(key_event(Key::Enter));
    h.rt.frame(1.0 / 60.0);
    assert!(!h.rt.state.permission_picker.open);
    assert_eq!(
        h.rt.state.session_permissions["sess-1"].permission_mode,
        Some(PermissionMode::Ask)
    );
    h.wait_until(|s| s.session_permissions["sess-1"].effective() == PermissionMode::Ask);
    let reqs = srv.take_patches();
    assert_eq!(reqs.len(), 1);
    assert_eq!(reqs[0].path, "/api/sessions/sess-1");
    assert_eq!(
        serde_json::from_str::<Value>(&reqs[0].body).unwrap(),
        json!({"permission_mode": "ask"})
    );

    // Click Default -> sends explicit {"permission_mode": null}.
    h.rt.click(PERMISSION_BTN);
    h.rt.frame(1.0 / 60.0);
    h.rt.click("permission-opt-default");
    h.wait_until(|s| {
        let info = &s.session_permissions["sess-1"];
        info.permission_mode.is_none() && info.effective() == PermissionMode::FullAccess
    });
    let reqs2 = srv.take_patches();
    assert_eq!(reqs2.len(), 1);
    assert_eq!(
        serde_json::from_str::<Value>(&reqs2[0].body).unwrap(),
        json!({"permission_mode": null})
    );
}

#[test]
fn disabled_when_offline_running_compacting_or_summarizing() {
    let srv = FixtureServer::start(json!({
        "id": "sess-1",
        "permission_mode": "ask",
        "effective_permission_mode": "ask",
        "permission_modes": ["ask", "accept-edits", "full-access"],
    }));
    let mut h = Harness::new(&srv, (1200.0, 800.0), true);

    for setup in [
        (|s: &mut State| s.online = false) as fn(&mut State),
        |s| {
            s.online = true;
            s.bots[0].status = "running".into();
        },
        |s| {
            s.bots[0].status = "idle".into();
            s.bots[0].compacting = true;
        },
        |s| {
            s.bots[0].compacting = false;
            s.bots[0].summarizing = true;
        },
    ] {
        setup(&mut h.rt.state);
        h.rt.update(|_, _| {});
        h.rt.frame(1.0 / 60.0);
        h.rt.click(PERMISSION_BTN);
        h.rt.frame(1.0 / 60.0);
        assert!(!h.rt.state.permission_picker.open);
    }
}

#[test]
fn patch_failure_rolls_back_and_shows_error_toast() {
    let srv = FixtureServer::start(json!({
        "id": "sess-1",
        "permission_mode": "ask",
        "effective_permission_mode": "ask",
        "permission_modes": ["ask", "accept-edits", "full-access"],
    }));
    let mut h = Harness::new(&srv, (1200.0, 800.0), true);
    srv.session_patch.lock().unwrap().push_back(QueuedResp {
        status: 500,
        body: r#"{"error":"boom"}"#.into(),
        delay: Duration::ZERO,
    });

    h.rt.click(PERMISSION_BTN);
    h.rt.frame(1.0 / 60.0);
    h.rt.click("permission-opt-1");
    h.wait_until(|s| s.toast.is_some());

    assert_eq!(
        h.rt.state.session_permissions["sess-1"].permission_mode,
        Some(PermissionMode::Ask)
    );
    assert!(
        h.rt.state
            .toast
            .as_ref()
            .unwrap()
            .message
            .contains("Could not update permission mode")
    );
}

#[test]
fn two_quick_changes_late_failed_first_does_not_overwrite_second() {
    let srv = FixtureServer::start(json!({
        "id": "sess-1",
        "permission_mode": null,
        "effective_permission_mode": "full-access",
        "permission_modes": ["ask", "accept-edits", "full-access"],
    }));
    let mut h = Harness::new(&srv, (1200.0, 800.0), true);
    srv.session_patch.lock().unwrap().push_back(QueuedResp {
        status: 500,
        body: r#"{"error":"slow fail"}"#.into(),
        delay: Duration::from_millis(120),
    });
    srv.session_patch.lock().unwrap().push_back(QueuedResp {
        status: 200,
        body: json!({
            "id": "sess-1",
            "permission_mode": "accept-edits",
            "effective_permission_mode": "accept-edits",
            "permission_modes": ["ask", "accept-edits", "full-access"],
        })
        .to_string(),
        delay: Duration::ZERO,
    });

    // Click 1: Ask (slow 500)
    h.rt.click(PERMISSION_BTN);
    h.rt.frame(1.0 / 60.0);
    h.rt.click("permission-opt-0");
    // Click 2 immediately: Accept edits (fast 200)
    h.rt.click(PERMISSION_BTN);
    h.rt.frame(1.0 / 60.0);
    h.rt.click("permission-opt-1");

    h.wait_until(|s| s.session_permissions["sess-1"].effective() == PermissionMode::AcceptEdits);
    h.drain_replies();
    let patches = srv.take_patches();
    assert_eq!(
        patches
            .iter()
            .map(|request| serde_json::from_str::<Value>(&request.body).unwrap())
            .collect::<Vec<_>>(),
        [
            json!({"permission_mode": "ask"}),
            json!({"permission_mode": "accept-edits"})
        ]
    );
    assert_eq!(
        h.rt.state.session_permissions["sess-1"].permission_mode,
        Some(PermissionMode::AcceptEdits)
    );
    assert!(h.rt.state.toast.is_none());
}

#[test]
fn late_failure_during_chat_switch_leaves_new_picker_alone() {
    let srv = FixtureServer::start(json!({
        "id": "sess-1",
        "permission_mode": "ask",
        "effective_permission_mode": "ask",
        "permission_modes": ["ask", "accept-edits", "full-access"],
    }));
    let mut h = Harness::new(&srv, (1200.0, 800.0), true);
    h.rt.update(|s, _| {
        s.bots.push(Bot {
            id: "bot-2".into(),
            session_id: "sess-2".into(),
            name: "Other".into(),
            status: "idle".into(),
            ..Default::default()
        });
    });

    srv.session_patch.lock().unwrap().push_back(QueuedResp {
        status: 500,
        body: r#"{"error":"late refusal"}"#.into(),
        delay: Duration::from_millis(100),
    });
    h.rt.click(PERMISSION_BTN);
    h.rt.frame(1.0 / 60.0);
    h.rt.click("permission-opt-1");

    // Switch to bot-2 before its GET completes: picker must not show bot-1's mode.
    srv.session_get.lock().unwrap().push_back(QueuedResp {
        status: 200,
        body: json!({
            "id": "sess-2",
            "permission_mode": "accept-edits",
            "effective_permission_mode": "accept-edits",
            "permission_modes": ["ask", "accept-edits", "full-access"],
        })
        .to_string(),
        delay: Duration::from_millis(100),
    });
    h.rt.update(|s, _| s.select("bot-2"));
    h.rt.frame(1.0 / 60.0);
    assert!(find_el(&a11y(&h.rt), PERMISSION_BTN).is_none());

    h.wait_until(|s| s.session_permissions.contains_key("sess-2"));
    let tree = a11y(&h.rt);
    let btn = find_el(&tree, PERMISSION_BTN).unwrap();
    assert_eq!(
        btn.get("name").and_then(Value::as_str),
        Some("Permission mode: Accept edits")
    );

    assert!(h.rt.state.toast.is_none());
    let patches = srv.take_patches();
    assert_eq!(patches.len(), 1);
    assert_eq!(patches[0].path, "/api/sessions/sess-1");
}

#[test]
fn metadata_event_refreshes_current_permission() {
    let srv = FixtureServer::start(json!({
        "id": "sess-1",
        "permission_mode": "ask",
        "effective_permission_mode": "ask",
        "permission_modes": ["ask", "accept-edits", "full-access"],
    }));
    let mut h = Harness::new(&srv, (1200.0, 800.0), true);
    *srv.default_get.lock().unwrap() = json!({
        "id": "sess-1",
        "permission_mode": "full-access",
        "effective_permission_mode": "full-access",
        "permission_modes": ["ask", "accept-edits", "full-access"],
    })
    .to_string();
    h.rt.state
        .live(Incoming::Messages(vec![ServerMessage::Event(
            Event::SessionMetadataChanged {
                session_id: "sess-1".into(),
            },
        )]));
    h.wait_until(|s| {
        s.session_permissions
            .get("sess-1")
            .and_then(|p| p.permission_mode)
            == Some(PermissionMode::FullAccess)
    });
}

#[test]
fn server_switch_clears_picker_and_permissions() {
    let srv = FixtureServer::start(json!({
        "id": "sess-1",
        "permission_mode": "ask",
        "effective_permission_mode": "ask",
        "permission_modes": ["ask", "accept-edits", "full-access"],
    }));
    let mut h = Harness::new(&srv, (1200.0, 800.0), true);
    h.rt.click(PERMISSION_BTN);
    h.rt.frame(1.0 / 60.0);
    assert!(h.rt.state.permission_picker.open);
    h.rt.state.servers = ServerList {
        selected: Some("srv-a".into()),
        servers: vec![
            Server {
                id: "srv-a".into(),
                name: "Alpha".into(),
                base_url: srv.addr.clone(),
                has_token: false,
                remember_token: false,
                extra: Default::default(),
            },
            Server {
                id: "srv-b".into(),
                name: "Beta".into(),
                base_url: "http://127.0.0.1:1".into(),
                has_token: false,
                remember_token: false,
                extra: Default::default(),
            },
        ],
        extra: Default::default(),
    };
    h.rt.state.active_server_id = Some("srv-a".into());
    h.rt.state.switch_server_anyway("srv-b");
    assert!(h.rt.state.session_permissions.is_empty());
    assert!(!h.rt.state.permission_picker.open);
}

#[test]
fn reconnect_refreshes_effective_mode_and_supported_options() {
    let srv = FixtureServer::start(json!({
        "id": "sess-1",
        "permission_mode": "ask",
        "effective_permission_mode": "ask",
        "permission_modes": ["ask", "accept-edits", "full-access"],
    }));
    let mut h = Harness::new(&srv, (1200.0, 800.0), true);
    *srv.default_get.lock().unwrap() = json!({
        "id": "sess-1",
        "permission_mode": "accept-edits",
        "effective_permission_mode": "accept-edits",
        "permission_modes": ["accept-edits", "full-access"],
    })
    .to_string();
    h.rt.update(|s, _| s.live(Incoming::Down));
    assert!(h.rt.state.lost);
    h.rt.update(|s, _| s.live(Incoming::Up));
    h.wait_until(|s| s.session_permissions["sess-1"].effective() == PermissionMode::AcceptEdits);
    h.rt.click(PERMISSION_BTN);
    h.rt.frame(1.0 / 60.0);
    assert!(find_el(&a11y(&h.rt), "permission-opt-2").is_none());
}

#[test]
fn draft_page_keeps_choice_and_sends_after_create_even_if_patch_fails() {
    let srv = FixtureServer::start(json!({
        "id": "sess-new",
        "selected_model": "anthropic/claude-sonnet-4",
        "permission_mode": "accept-edits",
        "effective_permission_mode": "accept-edits",
        "permission_modes": ["ask", "accept-edits", "full-access"],
    }));
    let mut h = Harness::new(&srv, (1200.0, 800.0), true);
    h.rt.update(|s, _| s.open_draft_in_project("p1"));
    h.rt.frame(1.0 / 60.0);
    srv.take_recorded();

    // Pick Accept edits in draft.
    h.rt.click(PERMISSION_BTN);
    h.rt.frame(1.0 / 60.0);
    h.rt.click("permission-opt-1");
    h.rt.frame(1.0 / 60.0);
    assert_eq!(
        h.rt.state.new_sessions.permission_mode,
        Some(PermissionMode::AcceptEdits)
    );

    // Even if permission PATCH returns 500, session creation succeeds and opens the chat.
    srv.session_patch.lock().unwrap().push_back(QueuedResp {
        status: 500,
        body: r#"{"error":"patch failed"}"#.into(),
        delay: Duration::ZERO,
    });
    h.rt.update(|s, _| {
        let key = s.new_session_target().unwrap().key();
        s.new_sessions
            .texts
            .insert(key, rune::TextEdit::new("hello world"));
        s.send_draft();
    });
    h.wait_until(|s| s.new_session_target().is_none());

    let reqs: Vec<_> = srv
        .take_recorded()
        .into_iter()
        .filter(|request| {
            matches!(
                request.path.as_str(),
                "/api/workspaces/ws-1/sessions" | "/api/sessions/sess-new"
            )
        })
        .collect();
    let paths: Vec<String> = reqs
        .iter()
        .map(|r| format!("{} {}", r.method, r.path))
        .collect();
    assert_eq!(
        paths[..3],
        [
            "POST /api/workspaces/ws-1/sessions",
            "GET /api/sessions/sess-new",
            "PATCH /api/sessions/sess-new",
        ]
    );
    assert!(
        reqs[2]
            .body
            .contains("\"permission_mode\":\"accept-edits\"")
    );
}
