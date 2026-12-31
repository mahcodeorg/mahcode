use mahcode_app::model::socket::Incoming;
use mahcode_app::model::wire::{Event, ServerMessage};
use mahcode_app::ui::{self, ChildKind, Request};
use rune::{Key, KeyEvent, Mods};
use serde_json::json;

use super::overlay::Harness;

#[test]
fn same_child_reopened_rejects_first_read() {
    let mut h = Harness::open("overlay_reopened", &[], (1200.0, 800.0));
    h.open_child("kid", ChildKind::Subagent);
    let old = h.rt.state.child_overlay.as_ref().unwrap().seq;
    h.rt.update(|s, tx| s.close_all_child_overlays(Some(tx)));
    h.open_child("kid", ChildKind::Subagent);
    h.rt.update(|s, _| {
        s.apply(mahcode_app::ui::Reply::ChildSession {
            session_id: "kid".into(),
            generation: s.generation,
            seq: old,
            replace_only_when_persisted: false,
            result: Err("stale".into()),
        });
    });
    assert!(
        h.rt.state
            .child_overlay
            .as_ref()
            .unwrap()
            .load_error
            .is_none()
    );
}

#[test]
fn overlay_paginates_without_loading_older_messages_in_main_chat() {
    let messages: Vec<_> = (0..75)
        .map(|i| {
            json!({
                "id": format!("child-{i}"),
                "role": "user",
                "content": format!("Child message {i}"),
                "created_at": "2026-03-01T10:00:00Z",
            })
        })
        .collect();
    let mut h = Harness::open(
        "overlay_older",
        &[("m_kid.json", json!(messages))],
        (1200.0, 800.0),
    );
    h.open_child("kid", ChildKind::Subagent);
    h.serve();
    assert_eq!(
        h.rt.state
            .child_overlay
            .as_ref()
            .unwrap()
            .chat
            .transcript
            .messages
            .len(),
        60
    );
    for _ in 0..15 {
        h.rt.wheel(900.0, 250.0, 500.0);
        h.rt.frame(0.1);
        h.serve();
    }
    assert_eq!(
        h.rt.state
            .child_overlay
            .as_ref()
            .unwrap()
            .chat
            .transcript
            .messages
            .len(),
        75
    );
    assert!(h.rt.state.chats["s1"].transcript.messages.is_empty());
}

#[test]
fn one_child_socket_batch_rebuilds_once() {
    let mut h = Harness::open("overlay_batch", &[], (1200.0, 800.0));
    h.open_child("kid", ChildKind::Subagent);
    h.serve();
    let before = h.rt.state.child_overlay.as_ref().unwrap().chat.revision;
    h.rt.update(|s, _| {
        s.live(Incoming::Messages(
            (0..30)
                .map(|_| {
                    ServerMessage::Event(Event::TokenDelta {
                        session_id: "kid".into(),
                        message_id: "step".into(),
                        delta: "a".into(),
                    })
                })
                .collect(),
        ));
    });
    let overlay = h.rt.state.child_overlay.as_ref().unwrap();
    assert_eq!(overlay.chat.revision, before + 1);
    assert_eq!(overlay.chat.transcript.messages[0].content, "a".repeat(30));
}

#[test]
fn completion_stops_the_overlay_immediately_and_waits_to_read_history() {
    let mut h = Harness::open("overlay_completion_timer", &[], (1200.0, 800.0));
    h.open_child("kid", ChildKind::Subagent);
    h.serve();
    assert!(h.rt.state.has_running_clock());
    h.emit(Event::SubagentCompleted {
        parent_session_id: "s1".into(),
        child_session_id: "kid".into(),
        success: true,
        summary: None,
    });
    assert!(!h.rt.state.has_running_clock());
    for _ in 0..10 {
        h.rt.frame(0.01);
    }
    assert!(
        !h.requests
            .try_iter()
            .any(|r| matches!(r, Request::ChildSession { .. }))
    );
    for _ in 0..20 {
        h.rt.frame(0.01);
    }
    assert!(h.requests.try_iter().any(|r| matches!(
        r,
        Request::ChildSession {
            replace_only_when_persisted: true,
            ..
        }
    )));
}

#[test]
fn attached_polling_stops_after_first_live_delta() {
    let mut h = Harness::open("overlay_attached_timer", &[], (1200.0, 800.0));
    h.open_child("attached", ChildKind::Attached);
    h.serve();
    for _ in 0..39 {
        h.rt.frame(0.1);
    }
    assert!(
        !h.requests
            .try_iter()
            .any(|r| matches!(r, Request::ChildSession { .. }))
    );
    for _ in 0..4 {
        h.rt.frame(0.1);
    }
    assert!(
        h.requests
            .try_iter()
            .any(|r| matches!(r, Request::ChildSession { .. }))
    );
    h.emit(Event::TokenDelta {
        session_id: "attached".into(),
        message_id: "live".into(),
        delta: "Live".into(),
    });
    for _ in 0..50 {
        h.rt.frame(0.1);
    }
    assert!(
        !h.requests
            .try_iter()
            .any(|r| matches!(r, Request::ChildSession { .. }))
    );
}

#[test]
fn normalized_history_calls_are_updated_in_both_transcripts() {
    let messages = |id: &str| {
        json!([{
            "id": id, "role": "assistant", "content": "", "created_at": "2026-03-01T10:00:00Z",
            "tool_calls": [{"id": format!("{id}:call"), "tool_name": "subagent", "arguments": {}}]
        }])
    };
    let mut h = Harness::open(
        "overlay_scoped_call_ids",
        &[
            ("m_s1.json", messages("main-step")),
            ("m_kid.json", messages("child-step")),
        ],
        (1200.0, 800.0),
    );
    h.open_child("kid", ChildKind::Subagent);
    h.serve();
    for (session_id, message_id, child) in [
        ("s1", "main-step", "main-worker"),
        ("kid", "child-step", "nested-worker"),
    ] {
        h.emit(Event::ToolStarted {
            session_id: session_id.into(),
            message_id: message_id.into(),
            call_id: "call".into(),
            tool_name: "subagent".into(),
            arguments: Some(json!({"agent":"Worker"})),
        });
        h.emit(Event::SubagentSpawned {
            parent_session_id: session_id.into(),
            child_session_id: child.into(),
            call_id: Some("call".into()),
            agent: "Worker".into(),
            model_id: None,
        });
        h.emit(Event::ToolCompleted {
            session_id: session_id.into(),
            call_id: "call".into(),
            is_error: false,
            message_id: message_id.into(),
            output: Some("answer".into()),
        });
        let chat =
            h.rt.state
                .transcript_chat(session_id, session_id == "kid")
                .unwrap();
        let calls = &chat.transcript.messages[0].tool_calls;
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].result.as_deref(), Some("answer"));
        assert_eq!(
            chat.resolved_subagents["call"].session_id.as_deref(),
            Some(child)
        );
    }
}

#[test]
fn server_switch_closes_the_log_and_discards_the_in_flight_reply() {
    let mut h = Harness::open("overlay_server_switch", &[], (1200.0, 800.0));
    h.open_child("kid", ChildKind::Subagent);
    let late = h.rt.state.child_overlay.as_ref().unwrap().seq;
    let generation = h.rt.state.generation;
    h.rt.update(|s, _| {
        s.servers.servers.push(mahcode_app::model::servers::Server {
            id: "fixture-switch".into(),
            name: "Fixture switch".into(),
            base_url: "http://127.0.0.1:9".into(),
            has_token: false,
            remember_token: false,
            extra: Default::default(),
        });
        assert_eq!(
            s.switch_server("fixture-switch"),
            mahcode_app::ui::SwitchOutcome::Switched
        );
        assert!(s.child_stack.is_empty());
        assert!(s.child_log.root_session_id().is_empty());
    });
    h.open_child("kid", ChildKind::Subagent);
    assert!(h.rt.state.child_overlay.as_ref().unwrap().seq > late);
    h.rt.update(|s, _| {
        s.apply(mahcode_app::ui::Reply::ChildSession {
            session_id: "kid".into(),
            generation,
            seq: late,
            replace_only_when_persisted: false,
            result: Err("old server".into()),
        });
    });
    assert!(
        h.rt.state
            .child_overlay
            .as_ref()
            .unwrap()
            .load_error
            .is_none()
    );
}

#[test]
fn escape_closes_viewer_then_menu_then_child_log() {
    let mut h = Harness::open("overlay_escape_viewer", &[], (1200.0, 800.0));
    h.open_child("kid", ChildKind::Subagent);
    h.serve();
    h.rt.update(|s, _| s.sidebar.options_open = true);
    h.rt.frame(1.0 / 60.0);
    h.rt.update(|s, _| {
        ui::viewer::open(
            s,
            vec![ui::viewer::ViewerItem {
                key: mahcode_app::model::pictures::PictureKey::Attachment {
                    session_id: "kid".into(),
                    name: "invented.png".into(),
                },
                caption: "Fixture".into(),
                name: "invented.png".into(),
                opener_key: "subagent-overlay-panel".into(),
            }],
            0,
        );
    });
    h.rt.frame(1.0 / 60.0);
    h.esc();
    assert!(h.rt.state.viewer.is_none());
    assert!(h.rt.state.sidebar.options_open);
    assert!(h.rt.state.child_overlay.is_some());
    h.esc();
    assert!(!h.rt.state.sidebar.options_open);
    assert!(h.rt.state.child_overlay.is_some());
    h.esc();
    assert!(h.rt.state.child_overlay.is_none());
}

#[test]
fn selection_and_scrolling_stay_inside_the_child_transcript() {
    let messages = |who: &str| {
        json!((0..30).map(|i| json!({
        "id": format!("shared-{i}"), "role": "assistant", "content": format!("{who} reply {i}."),
        "created_at": "2026-03-01T10:00:00Z",
    })).collect::<Vec<_>>())
    };
    let mut h = Harness::open(
        "overlay_selection",
        &[
            ("m_s1.json", messages("Parent")),
            ("m_kid.json", messages("Child")),
        ],
        (1200.0, 800.0),
    );
    let clipboard = rune::clipboard::memory();
    h.rt.use_clipboard(&clipboard);
    h.open_child("kid", ChildKind::Subagent);
    h.serve();
    let (main_before, _) = h.rt.presented("md-shared-29").unwrap();
    let (child, _) = h.rt.presented("md-child-kid-shared-29").unwrap();
    let y = child[1] + child[3] / 2.0;
    h.rt.pointer_move(child[0] + 1.0, y);
    h.rt.pointer_down(child[0] + 1.0, y);
    for step in 1..=6 {
        h.rt.pointer_move(child[0] + child[2] * step as f32 / 6.0 - 1.0, y);
        h.rt.frame(1.0 / 60.0);
    }
    h.rt.pointer_up(child[0] + child[2] - 1.0, y);
    h.rt.key(KeyEvent {
        key: Key::Text("c".into()),
        mods: Mods {
            cmd: true,
            logo: cfg!(target_os = "macos"),
            ctrl: !cfg!(target_os = "macos"),
            ..Mods::default()
        },
    });
    h.rt.frame(1.0 / 60.0);
    let text = clipboard.text().expect("child selection");
    assert!(text.contains("Child reply 29"));
    assert!(!text.contains("Parent"));
    for _ in 0..5 {
        h.rt.wheel(900.0, 260.0, 500.0);
        h.rt.frame(0.06);
    }
    let (main_after, _) = h.rt.presented("md-shared-29").unwrap();
    assert_eq!(main_before, main_after);
    assert_ne!(
        h.rt.presented("md-child-kid-shared-29").map(|(r, _)| r),
        Some(child)
    );
}

#[test]
fn retry_replaces_the_partial_answer_and_shows_the_reason() {
    let mut h = Harness::open("overlay_provider_retry", &[], (1200.0, 800.0));
    h.open_child("kid", ChildKind::Subagent);
    h.serve();
    let delta = |text: &str| Event::TokenDelta {
        session_id: "kid".into(),
        message_id: "step".into(),
        delta: text.into(),
    };
    h.emit(delta("Discard me"));
    h.emit(Event::ProviderRetry {
        session_id: "kid".into(),
        message_id: "step".into(),
        attempt: 1,
        max_retries: 3,
        error: "fixture timeout".into(),
        retry_in_seconds: 4,
    });
    let overlay = h.rt.state.child_overlay.as_ref().unwrap();
    assert!(overlay.chat.transcript.messages[0].content.is_empty());
    assert!(
        overlay
            .chat
            .retrying
            .as_deref()
            .unwrap()
            .contains("fixture timeout")
    );
    h.emit(delta("Keep me"));
    let overlay = h.rt.state.child_overlay.as_ref().unwrap();
    assert_eq!(overlay.chat.transcript.messages[0].content, "Keep me");
    assert!(overlay.chat.retrying.is_none());
}

#[test]
fn attached_session_can_be_opened_before_the_list_reports_it() {
    let mut h = Harness::open("overlay_unlisted", &[], (390.0, 844.0));
    h.open_child("attached", ChildKind::Attached);
    h.serve();
    h.rt.click("subagent-overlay-open-session");
    h.rt.frame(1.0 / 60.0);
    assert_eq!(h.rt.state.managed_session_id(), Some("attached"));
    assert!(h.rt.state.child_stack.is_empty());
}

#[test]
fn same_server_reconnect_reopens_the_log_after_restoring_the_chat() {
    let mut h = Harness::open("overlay_manual_reconnect", &[], (1200.0, 800.0));
    h.open_child("kid", ChildKind::Subagent);
    h.serve();
    h.emit(Event::TokenDelta {
        session_id: "kid".into(),
        message_id: "live".into(),
        delta: "Retained text".into(),
    });
    let old_seq = h.rt.state.child_overlay.as_ref().unwrap().seq;
    h.rt.update(|s, _| {
        s.servers.servers.push(mahcode_app::model::servers::Server {
            id: "fixture".into(),
            name: "Fixture".into(),
            base_url: "http://127.0.0.1:9".into(),
            has_token: false,
            remember_token: false,
            extra: Default::default(),
        });
        s.active_server_id = Some("fixture".into());
        assert!(s.reconnect());
        assert!(s.child_overlay.is_none());
        s.apply(mahcode_app::ui::Reply::Bots(
            mahcode_app::model::api::parse_bots(
                r#"[{"id":"b1","session_id":"s1","name":"Builder","status":"idle"}]"#,
            ),
        ));
    });
    h.serve();
    let overlay = h.rt.state.child_overlay.as_ref().unwrap();
    assert!(overlay.seq > old_seq);
    assert_eq!(overlay.chat.transcript.messages[0].content, "Retained text");
}
