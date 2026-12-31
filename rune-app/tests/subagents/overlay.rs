use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};

use mahcode_app::loader;
use mahcode_app::model::child_event_log::ChildEventLog;
use mahcode_app::model::overview::api::{Data, Want};
use mahcode_app::model::overview::types::Session;
use mahcode_app::model::rows::RowKind;
use mahcode_app::model::socket::Incoming;
use mahcode_app::model::source::Source;
use mahcode_app::model::wire::{Event, ServerMessage};
use mahcode_app::ui::{self, ActivePage, ChildKind, ChildRef, Request, State};
use rune::{App, AppSpec, Env, Key, KeyEvent, Mods, Runtime};
use serde_json::{Value, json};

fn write_fixtures(name: &str, files: &[(&str, Value)]) -> Source {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    std::fs::create_dir_all(&dir).unwrap();
    let bots = json!([
        {"id": "b1", "session_id": "s1", "name": "Builder", "description": "Writes code",
         "icon": "avatar:201", "status": "idle"},
        {"id": "b2", "session_id": "s2", "name": "Planner", "description": "Plans",
         "icon": "avatar:202", "status": "idle"}
    ]);
    std::fs::write(dir.join("bots.json"), bots.to_string()).unwrap();
    for (file, val) in files {
        std::fs::write(dir.join(file), val.to_string()).unwrap();
    }
    Source::Fixtures(dir)
}

struct Harness {
    rt: Runtime<State>,
    requests: Receiver<Request>,
    source: Source,
}

impl Harness {
    fn open(name: &str, files: &[(&str, Value)], size: (f32, f32)) -> Self {
        let source = write_fixtures(name, files);
        let (tx, requests) = mpsc::channel();
        let mut state = State::new(source.name(), tx);
        state.retry();
        loader::serve_pending(&mut state, &requests, &source);
        state.select("b1");
        loader::serve_pending(&mut state, &requests, &source);
        let mut spec = AppSpec::without_init("test", size, ui::view);
        spec.poll = Some(ui::poll);
        let rt = App::new(spec)
            .init(move || state)
            .headless_runtime(size, Env::new(true, 1.0));
        let mut h = Self {
            rt,
            requests,
            source,
        };
        h.serve();
        h
    }

    fn serve(&mut self) {
        let asked: Vec<Request> = self.requests.try_iter().collect();
        for req in asked {
            if let Some(reply) = loader::fetch(&self.source, req) {
                self.rt.update(|s, _| s.apply(reply));
            }
        }
        self.rt.frame(1.0 / 60.0);
    }

    fn open_all_turns(&mut self, sid: &str) {
        self.rt.update(|s, _| {
            let folds: Vec<String> = s
                .chats
                .get(sid)
                .map(|c| {
                    c.rows
                        .iter()
                        .filter_map(|r| match &r.kind {
                            RowKind::Turn {
                                fold, open: false, ..
                            } => Some(fold.clone()),
                            _ => None,
                        })
                        .collect()
                })
                .unwrap_or_default();
            for fold in folds {
                s.toggle_turn(&fold);
            }
        });
        self.rt.frame(1.0 / 60.0);
    }

    fn open_child(&mut self, id: &str, kind: ChildKind) {
        self.rt.update(|s, tx| {
            s.open_child_from_main(
                ChildRef {
                    session_id: id.into(),
                    agent: None,
                    status: Some(mahcode_app::model::subagent::ChildStatus::Running),
                    kind,
                    opener_key: None,
                },
                tx,
            );
        });
    }

    fn emit(&mut self, event: Event) {
        self.rt
            .update(|s, _| s.live(Incoming::Messages(vec![ServerMessage::Event(event)])));
        self.rt.frame(1.0 / 60.0);
    }

    fn text(&mut self) -> String {
        self.rt
            .elements()
            .into_iter()
            .filter_map(|e| e.text.or(e.label))
            .collect::<Vec<_>>()
            .join(" | ")
    }

    fn esc(&mut self) {
        self.rt.key(KeyEvent {
            key: Key::Escape,
            mods: Mods::default(),
        });
        self.rt.frame(1.0 / 60.0);
    }
}

#[test]
fn wide_drawer_geometry_nested_stack_escape_and_backdrop() {
    let main_msgs = json!([
        {"id": "u1", "role": "user", "content": "Go", "created_at": "2026-03-01T10:00:00Z"},
        {
            "id": "a1",
            "role": "assistant",
            "content": "Done.",
            "created_at": "2026-03-01T10:00:01Z",
            "tool_calls": [{
                "id": "c1",
                "tool_name": "subagent",
                "arguments": {"Role": "ParentWorker", "prompt": "Do work"},
                "result": "ok",
                "is_error": false,
                "child_session_id": "kid-1"
            }]
        }
    ]);
    let kid1_msgs = json!([
        {"id": "ku1", "role": "user", "content": "Do work", "created_at": "2026-03-01T10:00:02Z"},
        {
            "id": "ka1",
            "role": "assistant",
            "content": "Calling nested",
            "created_at": "2026-03-01T10:00:03Z",
            "tool_calls": [{
                "id": "kc1",
                "tool_name": "subagent",
                "arguments": {"Role": "NestedWorker", "prompt": "Leaf"},
                "result": "leaf ok",
                "is_error": false,
                "child_session_id": "kid-2"
            }]
        }
    ]);
    let kid2_msgs = json!([
        {"id": "k2u1", "role": "user", "content": "Leaf", "created_at": "2026-03-01T10:00:04Z"},
        {"id": "k2a1", "role": "assistant", "content": "Leaf result", "created_at": "2026-03-01T10:00:05Z"}
    ]);

    let mut h = Harness::open(
        "overlay_nested",
        &[
            ("m_s1.json", main_msgs),
            ("m_kid-1.json", kid1_msgs),
            ("m_kid-2.json", kid2_msgs),
        ],
        (1200.0, 800.0),
    );
    h.open_all_turns("s1");
    h.rt.click("tl-a1:c1");
    h.serve();

    assert!(h.rt.state.overlay_open());
    let els = h.rt.elements();
    let panel = els
        .iter()
        .find(|e| e.key.as_deref() == Some("subagent-overlay-panel"))
        .expect("overlay panel");
    // min(760, 0.92 * 1200) = 760
    assert!(
        (panel.rect[2] - 760.0).abs() < 1.0,
        "panel width: {:?}",
        panel.rect
    );
    let text = h.text();
    assert!(text.contains("ParentWorker"));
    assert!(text.contains("View only"));
    assert!(
        text.contains("Subagent sessions are view-only. Input goes to the parent conversation.")
    );
    assert!(!text.contains("Back to parent subagent"));

    // Open nested child from inside kid-1's transcript.
    h.rt.update(|s, _| {
        let folds: Vec<String> = s
            .child_overlay
            .as_ref()
            .map(|o| {
                o.chat
                    .rows
                    .iter()
                    .filter_map(|r| match &r.kind {
                        RowKind::Turn {
                            fold, open: false, ..
                        } => Some(fold.clone()),
                        _ => None,
                    })
                    .collect()
            })
            .unwrap_or_default();
        for f in folds {
            s.toggle_turn(&f);
        }
    });
    h.rt.frame(1.0 / 60.0);
    h.rt.click("tl-ka1:kc1");
    h.serve();

    assert_eq!(h.rt.state.child_stack.len(), 2);
    let nested_text = h.text();
    assert!(nested_text.contains("NestedWorker"));
    assert!(nested_text.contains("Back to parent subagent"));
    assert!(nested_text.contains("Leaf result"));

    // Escape goes one level back.
    h.esc();
    h.serve();
    assert_eq!(h.rt.state.child_stack.len(), 1);
    assert_eq!(h.rt.state.child_stack[0].session_id, "kid-1");

    // Open nested again, then press backdrop -> closes all!
    h.rt.update(|s, _| {
        let folds: Vec<String> = s
            .child_overlay
            .as_ref()
            .map(|o| {
                o.chat
                    .rows
                    .iter()
                    .filter_map(|r| match &r.kind {
                        RowKind::Turn {
                            fold, open: false, ..
                        } => Some(fold.clone()),
                        _ => None,
                    })
                    .collect()
            })
            .unwrap_or_default();
        for f in folds {
            s.toggle_turn(&f);
        }
    });
    h.rt.frame(1.0 / 60.0);
    h.rt.click("tl-ka1:kc1");
    h.serve();
    assert_eq!(h.rt.state.child_stack.len(), 2);
    h.rt.click("subagent-overlay-backdrop");
    h.rt.frame(1.0 / 60.0);
    assert!(h.rt.state.child_stack.is_empty());
    assert!(!h.rt.state.overlay_open());
}

#[test]
fn attached_session_overlay_and_open_session_and_phone_width() {
    let att_id = "38b0644a-126d-4342-9ded-0431a7dfc026";
    let main_msgs = json!([
        {"id": "u1", "role": "user", "content": "Spawn", "created_at": "2026-03-01T10:00:00Z"},
        {
            "id": "a1",
            "role": "assistant",
            "content": "",
            "created_at": "2026-03-01T10:00:01Z",
            "tool_calls": [{
                "id": "c-att",
                "tool_name": "create_session",
                "arguments": {"title": "API Worker"},
                "result": json!({"id": att_id, "status": "idle"}).to_string(),
                "is_error": false
            }]
        }
    ]);
    let att_msgs = json!([
        {"id": "au1", "role": "user", "content": "Work", "created_at": "2026-03-01T10:00:02Z"},
        {"id": "aa1", "role": "assistant", "content": "API ready", "created_at": "2026-03-01T10:00:03Z"}
    ]);
    let sessions = json!([
        {"id": att_id, "owner_session_id": "s1", "title": "API Worker", "status": "idle",
         "agent": "Code", "created_at": "2026-03-01T10:00:00Z"}
    ]);

    let mut h = Harness::open(
        "overlay_attached_phone",
        &[
            ("m_s1.json", main_msgs),
            (&format!("m_{att_id}.json"), att_msgs),
            ("sessions.json", sessions),
        ],
        (390.0, 844.0),
    );
    h.rt.update(|s, _| {
        s.overview.store.apply(
            &Want::Sessions,
            Ok(Data::Sessions(vec![Session {
                id: att_id.into(),
                owner_session_id: Some("s1".into()),
                title: Some("API Worker".into()),
                status: "idle".into(),
                ..Session::default()
            }])),
        );
    });
    h.open_all_turns("s1");
    h.rt.click("tl-a1:c-att");
    h.serve();

    let els = h.rt.elements();
    let panel = els
        .iter()
        .find(|e| e.key.as_deref() == Some("subagent-overlay-panel"))
        .expect("phone overlay panel");
    assert!((panel.rect[2] - 390.0).abs() < 1.0);

    let text = h.text();
    assert!(text.contains("Attached to Builder"));
    assert!(text.contains("Open session"));
    assert!(text.contains("Sessions are view-only here. Open the session to type."));
    assert!(text.contains("API ready"));

    // "Open session" opens the attached session as the page and closes the log.
    h.rt.click("subagent-overlay-open-session");
    h.serve();
    assert!(h.rt.state.child_stack.is_empty());
    assert_eq!(h.rt.state.managed_session_id(), Some(att_id));
}

#[test]
fn child_event_log_replay_buffering_and_no_duplicates() {
    let mut log = ChildEventLog::new("root".into(), 3);
    assert!(log.register("root", "kid"));
    assert!(log.register("kid", "nested"));
    assert!(!log.register("unrelated", "their-child"));
    log.record(&Event::SessionStatusChanged {
        session_id: "unrelated".into(),
        status: "running".into(),
    });
    assert!(log.events_for("unrelated").is_empty());
    for i in 0..5 {
        log.record(&Event::TokenDelta {
            session_id: "kid".into(),
            message_id: "m1".into(),
            delta: format!("{i}"),
        });
    }
    // Cap = 3 -> keeps last 3 ("2", "3", "4").
    let kept: Vec<String> = log
        .events_for("kid")
        .into_iter()
        .filter_map(|e| match e {
            Event::TokenDelta { delta, .. } => Some(delta),
            _ => None,
        })
        .collect();
    assert_eq!(kept, vec!["2", "3", "4"]);

    // Root's own events are not recorded.
    log.record(&Event::TokenDelta {
        session_id: "root".into(),
        message_id: "rm1".into(),
        delta: "x".into(),
    });
    assert!(log.events_for("root").is_empty());

    // Live replay + in-flight buffer + post-load event, each applied once.
    let main_msgs = json!([
        {"id": "u1", "role": "user", "content": "Go", "created_at": "2026-03-01T10:00:00Z"}
    ]);
    let kid_msgs = json!([
        {"id": "ku1", "role": "user", "content": "Do it", "created_at": "2026-03-01T10:00:01Z"}
    ]);
    let mut h = Harness::open(
        "overlay_replay_buffer",
        &[("m_s1.json", main_msgs), ("m_kid-live.json", kid_msgs)],
        (1200.0, 800.0),
    );

    h.emit(Event::SubagentSpawned {
        parent_session_id: "s1".into(),
        child_session_id: "kid-live".into(),
        call_id: None,
        agent: "LiveKid".into(),
        model_id: None,
    });
    // 1. Event before opening -> recorded in ChildEventLog.
    h.emit(Event::TokenDelta {
        session_id: "kid-live".into(),
        message_id: "km1".into(),
        delta: "Alpha ".into(),
    });

    // 2. Open overlay (request is now in flight; buffering == true).
    h.rt.update(|s, tx| {
        s.open_child_from_main(
            ChildRef {
                session_id: "kid-live".into(),
                agent: Some("LiveKid".into()),
                status: Some(mahcode_app::model::subagent::ChildStatus::Running),
                kind: ChildKind::Subagent,
                opener_key: None,
            },
            tx,
        );
    });

    // 3. Event while REST read is in flight -> buffered.
    h.emit(Event::TokenDelta {
        session_id: "kid-live".into(),
        message_id: "km1".into(),
        delta: "Beta ".into(),
    });

    // 4. REST read completes -> replays Alpha, applies Beta once.
    h.serve();

    // 5. Event after read -> applied directly.
    h.emit(Event::TokenDelta {
        session_id: "kid-live".into(),
        message_id: "km1".into(),
        delta: "Gamma".into(),
    });

    let content = &h
        .rt
        .state
        .child_overlay
        .as_ref()
        .unwrap()
        .chat
        .transcript
        .messages
        .last()
        .unwrap()
        .content;
    assert_eq!(content, "Alpha Beta Gamma");

    h.rt.update(|s, _| {
        s.live(Incoming::Down);
        s.live(Incoming::Up);
    });
    let requests: Vec<_> = h.requests.try_iter().collect();
    assert!(
        requests
            .iter()
            .any(|r| matches!(r, Request::ChildSession { .. }))
    );
    for request in requests {
        if let Some(reply) = loader::fetch(&h.source, request) {
            h.rt.update(|s, _| s.apply(reply));
        }
    }
    assert_eq!(
        h.rt.state
            .child_overlay
            .as_ref()
            .unwrap()
            .chat
            .transcript
            .messages
            .last()
            .unwrap()
            .content,
        "Alpha Beta Gamma"
    );
}

#[test]
fn late_reply_and_switches_and_two_transcripts_isolation() {
    let main_msgs = json!([
        {"id": "u1", "role": "user", "content": "Main prompt", "created_at": "2026-03-01T10:00:00Z"},
        {"id": "a1", "role": "assistant", "content": "Main reply", "created_at": "2026-03-01T10:00:01Z"}
    ]);
    let kid_msgs = json!([
        {"id": "ku1", "role": "user", "content": "Child prompt", "created_at": "2026-03-01T10:00:02Z"},
        {"id": "ka1", "role": "assistant", "content": "Child reply", "created_at": "2026-03-01T10:00:03Z"}
    ]);
    let mut h = Harness::open(
        "overlay_guards",
        &[("m_s1.json", main_msgs), ("m_kid-1.json", kid_msgs)],
        (1200.0, 800.0),
    );

    // Open overlay, capture its pending request, then close overlay BEFORE reply arrives.
    h.rt.update(|s, tx| {
        s.open_child_from_main(
            ChildRef {
                session_id: "kid-1".into(),
                agent: Some("Kid".into()),
                status: None,
                kind: ChildKind::Subagent,
                opener_key: None,
            },
            tx,
        );
    });
    let late_req = h.requests.try_iter().collect::<Vec<_>>();
    h.rt.update(|s, tx| s.close_all_child_overlays(Some(tx)));

    for req in late_req {
        if let Some(reply) = loader::fetch(&h.source, req) {
            h.rt.update(|s, _| s.apply(reply));
        }
    }
    assert!(
        h.rt.state.child_overlay.is_none(),
        "late reply for closed overlay must change nothing"
    );

    h.open_child("kid-1", ChildKind::Subagent);
    let seq = h.rt.state.child_overlay.as_ref().unwrap().seq;
    h.rt.update(|s, _| {
        s.apply(mahcode_app::ui::Reply::ChildSession {
            session_id: "kid-1".into(),
            generation: s.generation,
            seq,
            replace_only_when_persisted: false,
            result: Err("invented fixture error".into()),
        });
    });
    h.rt.frame(1.0 / 60.0);
    assert!(h.text().contains("invented fixture error"));
    h.rt.click("subagent-overlay-retry");
    h.serve();
    assert!(
        h.rt.state
            .child_overlay
            .as_ref()
            .unwrap()
            .load_error
            .is_none()
    );
    assert!(h.rt.state.overlay_open());

    // Two transcripts drawn at once: both Main reply and Child reply are in the UI tree,
    // and their scroll-wrap keys are disjoint.
    let els = h.rt.elements();
    assert!(
        els.iter()
            .any(|e| e.key.as_deref() == Some("chat-scroll-wrap"))
    );
    assert!(
        els.iter()
            .any(|e| e.key.as_deref() == Some("overlay-chat-scroll-wrap-kid-1"))
    );

    // Chat switch closes overlay and resets child_log.
    h.rt.update(|s, _| s.select("b2"));
    h.serve();
    assert!(!h.rt.state.overlay_open());
    assert_eq!(h.rt.state.child_log.root_session_id(), "s2");
    assert_eq!(h.rt.state.active_page, ActivePage::Chat);
}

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
