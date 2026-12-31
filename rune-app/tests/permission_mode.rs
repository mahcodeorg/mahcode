//! Permission mode tests (PARITY item 15) using Rune's headless runtime and a fixture HTTP server.
//! The picker lives in Bot Settings → General for a bot's session and on the overview card of a
//! session that is not a bot's; it is never in the composer.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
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
#[path = "permission_mode/toolbar.rs"]
mod toolbar;
use support::*;

fn git(branch: &str) -> mahcode_app::model::git::GitStatus {
    mahcode_app::model::git::GitStatus {
        is_git_repo: true,
        current_branch: Some(branch.into()),
        branches: vec![branch.into()],
        ..Default::default()
    }
}

const SETTINGS_OPT: [&str; 4] = [
    "prefs-permission-opt-default",
    "prefs-permission-opt-0",
    "prefs-permission-opt-1",
    "prefs-permission-opt-2",
];

fn settings_names(h: &Harness) -> Vec<String> {
    let tree = a11y(&h.rt);
    let group = find_el(&tree, "prefs-permission-mode").expect("permission mode section");
    let mut names = Vec::new();
    collect_names(group, &mut names);
    names
}

fn wait_open_settings(h: &mut Harness) {
    h.open_general();
    h.wait_until(|s| s.session_permissions.contains_key("sess-1"));
    // The General page is scrollable; wheel until the Permission mode section is in view.
    for _ in 0..40 {
        let visible =
            h.rt.presented(SETTINGS_OPT[0])
                .is_some_and(|(rect, _)| rect[1] >= 80.0 && rect[1] + rect[3] <= 660.0);
        if visible {
            break;
        }
        h.rt.wheel(700.0, 400.0, -120.0);
        h.rt.frame(1.0 / 60.0);
    }
    h.rt.frame(1.0 / 60.0);
}

#[test]
fn the_composer_and_the_draft_composer_have_no_permission_mode_button() {
    let srv = FixtureServer::start(json!({
        "id": "sess-1",
        "permission_mode": null,
        "effective_permission_mode": "full-access",
        "permission_modes": ["ask", "accept-edits", "full-access"],
    }));
    let mut h = Harness::new(&srv, (1200.0, 800.0), true);
    // The chat composer.
    let tree = a11y(&h.rt);
    assert!(find_el(&tree, PERMISSION_BTN).is_none());
    assert!(h.rt.presented(PERMISSION_BTN).is_none());

    // The new-session draft composer.
    h.rt.update(|s, _| s.open_draft_in_project("p1"));
    h.rt.frame(1.0 / 60.0);
    let tree = a11y(&h.rt);
    assert!(find_el(&tree, PERMISSION_BTN).is_none());
    assert!(h.rt.presented(PERMISSION_BTN).is_none());
}

#[test]
fn bot_settings_general_lists_default_and_only_supported_modes() {
    let srv = FixtureServer::start(json!({
        "id": "sess-1",
        "permission_mode": null,
        "effective_permission_mode": "ask",
        "permission_modes": ["ask", "full-access"],
    }));
    let mut h = Harness::new(&srv, (1200.0, 800.0), true);
    wait_open_settings(&mut h);

    let names = settings_names(&h);
    assert!(names.iter().any(|n| n == "Default (Ask for approval)"));
    assert!(names.iter().any(|n| n == "Inherit workspace/app default"));
    assert!(names.iter().any(|n| n == "Ask for approval"));
    assert!(names.iter().any(|n| n == "Full access"));
    assert!(!names.iter().any(|n| n == "Accept edits"));
    assert!(find_el(&a11y(&h.rt), SETTINGS_OPT[3]).is_none());
    // The composer never carries the picker.
    assert!(find_el(&a11y(&h.rt), PERMISSION_BTN).is_none());
}

#[test]
fn bot_settings_general_hidden_when_empty_or_personal_bot() {
    let srv = FixtureServer::start(json!({
        "id": "sess-1",
        "permission_mode": null,
        "effective_permission_mode": "full-access",
        "permission_modes": [],
    }));
    let mut h = Harness::new(&srv, (1200.0, 800.0), true);
    wait_open_settings(&mut h);
    assert!(find_el(&a11y(&h.rt), "prefs-permission-mode").is_none());

    // Personal bot never shows the section even if permissions exist.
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
    assert!(find_el(&a11y(&h.rt), "prefs-permission-mode").is_none());
}

#[test]
fn bot_settings_general_picks_a_mode_and_sends_the_patch() {
    let srv = FixtureServer::start(json!({
        "id": "sess-1",
        "permission_mode": null,
        "effective_permission_mode": "full-access",
        "permission_modes": ["ask", "accept-edits", "full-access"],
    }));
    let mut h = Harness::new(&srv, (1200.0, 800.0), true);
    wait_open_settings(&mut h);
    srv.take_patches();

    // Pressing Ask sends the same PATCH as the old composer picker.
    h.rt.click(SETTINGS_OPT[1]);
    h.rt.frame(1.0 / 60.0);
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
    // The section stays open and shows the new choice.
    let tree = a11y(&h.rt);
    assert!(find_el(&tree, "prefs-permission-mode").is_some());
    assert!(settings_names(&h).iter().any(|n| n == "Ask for approval"));

    // Pressing Default sends explicit {"permission_mode": null}.
    h.rt.click(SETTINGS_OPT[0]);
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
fn bot_settings_general_disabled_when_offline_running_compacting_or_summarizing() {
    let srv = FixtureServer::start(json!({
        "id": "sess-1",
        "permission_mode": "ask",
        "effective_permission_mode": "ask",
        "permission_modes": ["ask", "accept-edits", "full-access"],
    }));
    let mut h = Harness::new(&srv, (1200.0, 800.0), true);
    wait_open_settings(&mut h);
    srv.take_patches();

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
        h.rt.click(SETTINGS_OPT[2]);
        h.rt.frame(1.0 / 60.0);
        assert_eq!(
            h.rt.state.session_permissions["sess-1"].permission_mode,
            Some(PermissionMode::Ask)
        );
    }
    assert!(srv.take_patches().is_empty());
}

#[test]
fn bot_settings_general_failure_rolls_back_and_shows_error_toast() {
    let srv = FixtureServer::start(json!({
        "id": "sess-1",
        "permission_mode": "ask",
        "effective_permission_mode": "ask",
        "permission_modes": ["ask", "accept-edits", "full-access"],
    }));
    let mut h = Harness::new(&srv, (1200.0, 800.0), true);
    wait_open_settings(&mut h);
    srv.session_patch.lock().unwrap().push_back(QueuedResp {
        status: 500,
        body: r#"{"error":"boom"}"#.into(),
        delay: Duration::ZERO,
    });

    h.rt.click(SETTINGS_OPT[2]);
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
    wait_open_settings(&mut h);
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

    // Pressing Ask (slow 500) then Accept edits (fast 200) right away.
    h.rt.click(SETTINGS_OPT[1]);
    h.rt.click(SETTINGS_OPT[2]);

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
fn late_failure_after_settings_closed_leaves_another_chat_alone() {
    let srv = FixtureServer::start(json!({
        "id": "sess-1",
        "permission_mode": "ask",
        "effective_permission_mode": "ask",
        "permission_modes": ["ask", "accept-edits", "full-access"],
    }));
    let mut h = Harness::new(&srv, (1200.0, 800.0), true);
    wait_open_settings(&mut h);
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
    h.rt.click(SETTINGS_OPT[2]);

    // Close the settings and switch to bot-2 before its GET completes.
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
    h.rt.update(|s, _| {
        s.close_preferences();
        s.select("bot-2");
    });
    h.rt.frame(1.0 / 60.0);
    h.wait_until(|s| s.session_permissions.contains_key("sess-2"));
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
    h.rt.update(|s, tx| s.open_permission_picker(tx));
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
fn reconnect_refreshes_effective_mode_and_supported_options_in_settings() {
    let srv = FixtureServer::start(json!({
        "id": "sess-1",
        "permission_mode": "ask",
        "effective_permission_mode": "ask",
        "permission_modes": ["ask", "accept-edits", "full-access"],
    }));
    let mut h = Harness::new(&srv, (1200.0, 800.0), true);
    wait_open_settings(&mut h);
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
    let names = settings_names(&h);
    assert!(names.iter().any(|n| n == "Accept edits"));
    assert!(!names.iter().any(|n| n == "Ask for approval"));
    assert!(find_el(&a11y(&h.rt), SETTINGS_OPT[3]).is_none());
}

#[test]
fn button_label_no_jump_and_truncates_at_390_large_text() {
    // The permission button is no longer in the composer toolbar; its old space must not
    // leave the composer box jumping when permissions arrive.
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
        s.chats.get_mut("sess-1").unwrap().git =
            Some(git("an-unusually-long-feature-branch-for-the-greenhouse"));
    });
    h.rt.frame(1.0 / 60.0);
    assert!(find_el(&a11y(&h.rt), PERMISSION_BTN).is_none());
    let box_with = h.rt.presented("composer-box").unwrap().0;
    h.rt.update(|s, _| s.session_permissions.clear());
    h.rt.frame(1.0 / 60.0);
    assert!(find_el(&a11y(&h.rt), PERMISSION_BTN).is_none());
    let box_without = h.rt.presented("composer-box").unwrap().0;
    assert!(
        box_with == box_without,
        "composer jumped: with={box_with:?}, without={box_without:?}"
    );
}

// ----- Non-bot session overview card -----

fn card_server() -> FixtureServer {
    FixtureServer::start(json!({
        "id": "sess-1",
        "permission_mode": null,
        "effective_permission_mode": "full-access",
        "permission_modes": ["ask", "accept-edits", "full-access"],
    }))
}

#[test]
fn a_non_bot_sessions_card_offers_the_permission_mode_picker() {
    let srv = card_server();
    let mut h = Harness::new(&srv, (1500.0, 900.0), true);
    h.open_session("plain");
    h.rt.frame(1.0 / 60.0);

    let tree = a11y(&h.rt);
    assert!(find_el(&tree, "session-card-permission").is_some());
    let btn = find_el(&tree, PERMISSION_BTN).expect("card permission button");
    assert_eq!(
        btn.get("name").and_then(Value::as_str),
        Some("Permission mode: Default (Full access)")
    );

    // Opening the card's popover lists the same choices as before.
    h.rt.click(PERMISSION_BTN);
    h.rt.frame(1.0 / 60.0);
    let tree = a11y(&h.rt);
    let pop = find_el(&tree, PERMISSION_POPOVER).expect("popover open");
    let mut names = Vec::new();
    collect_names(pop, &mut names);
    assert!(names.iter().any(|n| n == "Default (Full access)"));
    assert!(names.iter().any(|n| n == "Ask for approval"));
    assert!(names.iter().any(|n| n == "Accept edits"));
    assert!(names.iter().any(|n| n == "Full access"));
    h.rt.key(key_event(Key::Escape));
    h.rt.frame(1.0 / 60.0);
    assert!(!h.rt.state.permission_picker.open);
    assert_eq!(h.rt.focused_key().as_deref(), Some(PERMISSION_BTN));

    // Picking a mode from the card sends the PATCH for the session.
    srv.take_patches();
    h.rt.click(PERMISSION_BTN);
    h.rt.frame(1.0 / 60.0);
    h.rt.click("permission-opt-0");
    h.wait_until(|s| s.session_permissions["plain"].effective() == PermissionMode::Ask);
    let reqs = srv.take_patches();
    assert_eq!(reqs.len(), 1);
    assert_eq!(reqs[0].path, "/api/sessions/plain");
    assert_eq!(
        serde_json::from_str::<Value>(&reqs[0].body).unwrap(),
        json!({"permission_mode": "ask"})
    );
    let tree = a11y(&h.rt);
    let btn = find_el(&tree, PERMISSION_BTN).unwrap();
    assert_eq!(
        btn.get("name").and_then(Value::as_str),
        Some("Permission mode: Ask for approval")
    );
}

#[test]
fn a_non_bot_sessions_card_hides_the_picker_when_private_or_empty() {
    let srv = FixtureServer::start(json!({
        "id": "sess-1",
        "permission_mode": null,
        "effective_permission_mode": "full-access",
        "permission_modes": [],
    }));
    let mut h = Harness::new(&srv, (1500.0, 900.0), true);
    h.open_session("plain");
    h.rt.frame(1.0 / 60.0);
    assert!(find_el(&a11y(&h.rt), PERMISSION_BTN).is_none());

    // Even with modes, a private session's card never shows it.
    let srv2 = FixtureServer::start(json!({
        "id": "priv",
        "permission_mode": "ask",
        "effective_permission_mode": "ask",
        "permission_modes": ["ask", "accept-edits", "full-access"],
    }));
    let mut h = Harness::new(&srv2, (1500.0, 900.0), true);
    h.open_session_with("priv", true);
    h.rt.update(|s, _| {
        s.session_permissions.insert(
            "priv".into(),
            serde_json::from_value(json!({
                "permission_mode": null,
                "effective_permission_mode": "full-access",
                "permission_modes": ["ask", "accept-edits", "full-access"]
            }))
            .unwrap(),
        );
    });
    h.rt.frame(1.0 / 60.0);
    assert!(find_el(&a11y(&h.rt), "session-card-permission").is_none());
}

#[test]
fn card_popover_keyboard_wraps_and_patches() {
    let srv = card_server();
    let mut h = Harness::new(&srv, (1500.0, 900.0), true);
    h.open_session("plain");
    h.rt.frame(1.0 / 60.0);
    srv.take_patches();

    // Open, ArrowUp from Default (0) wraps to last (3 = Full access); ArrowDown wraps to 0.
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

    // ArrowDown -> Ask, Enter -> PATCH {"permission_mode":"ask"}.
    h.rt.click(PERMISSION_BTN);
    h.rt.frame(1.0 / 60.0);
    h.rt.key(key_event(Key::Down));
    h.rt.frame(1.0 / 60.0);
    assert_eq!(h.rt.focused_key().as_deref(), Some("permission-opt-0"));
    h.rt.key(key_event(Key::Enter));
    h.rt.frame(1.0 / 60.0);
    assert!(!h.rt.state.permission_picker.open);
    h.wait_until(|s| s.session_permissions["plain"].effective() == PermissionMode::Ask);
    let reqs = srv.take_patches();
    assert_eq!(reqs.len(), 1);
    assert_eq!(
        serde_json::from_str::<Value>(&reqs[0].body).unwrap(),
        json!({"permission_mode": "ask"})
    );
}

/// A draft with a first message typed in; what goes out over the socket is counted.
fn draft_with_message(srv: &FixtureServer) -> (Harness, Arc<AtomicUsize>) {
    let mut h = Harness::new(srv, (1200.0, 800.0), true);
    let sent = Arc::new(AtomicUsize::new(0));
    let count = Arc::clone(&sent);
    h.rt.update(|s, _| {
        s.link = Some(Box::new(move |_| {
            count.fetch_add(1, Ordering::Relaxed);
        }));
        s.open_draft_in_project("p1");
        let key = s.new_session_target().unwrap().key();
        s.new_sessions
            .texts
            .insert(key, rune::TextEdit::new("hello world"));
    });
    h.rt.frame(1.0 / 60.0);
    srv.take_recorded();
    (h, sent)
}

fn new_session_server() -> FixtureServer {
    FixtureServer::start(json!({
        "id": "sess-new",
        "selected_model": "anthropic/claude-sonnet-4",
        "permission_mode": null,
        "effective_permission_mode": "full-access",
        "permission_modes": ["ask", "accept-edits", "full-access"],
    }))
}

#[test]
fn a_draft_sends_without_a_permission_mode() {
    let srv = new_session_server();
    let (mut h, sent) = draft_with_message(&srv);
    assert!(find_el(&a11y(&h.rt), PERMISSION_BTN).is_none());
    h.rt.click("send");
    h.wait_until(|s| s.new_session_target().is_none());
    let created = srv
        .take_recorded()
        .into_iter()
        .filter(|r| r.method == "POST" && r.path == "/api/workspaces/ws-1/sessions")
        .count();
    assert_eq!(created, 1);
    assert!(sent.load(Ordering::Relaxed) > 0);
}
