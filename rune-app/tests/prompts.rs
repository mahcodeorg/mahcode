//! Fixture-server and headless UI tests for PARITY item 2 (questions and permissions).

mod frame_support;

use std::net::{TcpListener, TcpStream};
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver};
use std::time::Duration;

use frame_support::Harness;
use mahcode_app::model::servers::{Server, ServerList};
use mahcode_app::model::socket::{Incoming, Socket};
use mahcode_app::model::wire::{Event, PermissionDecision, QuestionOption, ServerMessage};
use mahcode_app::ui::State;
use rune::{Key, KeyEvent, Mods};
use serde_json::{Value, json};
use tungstenite::{Message, WebSocket};

const PATIENCE: Duration = Duration::from_secs(5);

struct FixtureWs {
    server: TcpListener,
    socket: Arc<Socket>,
    peer: WebSocket<TcpStream>,
    heard: Receiver<Incoming>,
}

impl FixtureWs {
    fn start() -> Self {
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", server.local_addr().unwrap());
        let (tx, heard) = mpsc::channel();
        let socket = Arc::new(
            Socket::start(&url, move |inc| {
                let _ = tx.send(inc);
            })
            .unwrap(),
        );
        let (stream, _) = server.accept().unwrap();
        stream.set_read_timeout(Some(PATIENCE)).unwrap();
        let peer = tungstenite::accept(stream).unwrap();
        assert_eq!(heard.recv_timeout(PATIENCE).unwrap(), Incoming::Up);
        Self {
            server,
            socket,
            peer,
            heard,
        }
    }

    fn bind_to(&self, state: &mut State) {
        let sock = Arc::clone(&self.socket);
        state.online = true;
        state.lost = false;
        state.link = Some(Box::new(move |cmd| {
            sock.send(cmd);
        }));
    }

    fn send_server(&mut self, msg: Value) {
        self.peer.send(Message::text(msg.to_string())).unwrap();
    }

    fn drain_to(&mut self, state: &mut State) {
        let inc = self.heard.recv_timeout(PATIENCE).unwrap();
        state.live(inc);
    }

    fn drain_until(&mut self, state: &mut State, pred: impl Fn(&State) -> bool) {
        while !pred(state) {
            self.drain_to(state);
        }
    }

    fn read_command(&mut self) -> Value {
        let msg = self.peer.read().unwrap();
        serde_json::from_str(msg.to_text().unwrap()).unwrap()
    }

    fn assert_no_command(&mut self) {
        self.peer
            .get_mut()
            .set_read_timeout(Some(Duration::from_millis(80)))
            .unwrap();
        let res = self.peer.read();
        self.peer
            .get_mut()
            .set_read_timeout(Some(PATIENCE))
            .unwrap();
        assert!(res.is_err(), "expected no command, got {res:?}");
    }

    fn reconnect(&mut self, state: &mut State) {
        self.peer.close(None).unwrap();
        assert_eq!(self.heard.recv_timeout(PATIENCE).unwrap(), Incoming::Down);
        state.live(Incoming::Down);
        let (stream, _) = self.server.accept().unwrap();
        stream.set_read_timeout(Some(PATIENCE)).unwrap();
        self.peer = tungstenite::accept(stream).unwrap();
        assert_eq!(self.heard.recv_timeout(PATIENCE).unwrap(), Incoming::Up);
        state.live(Incoming::Up);
        // Consume Watch command sent on reconnect.
        let watch = self.read_command();
        assert_eq!(watch["command"], "watch");
    }
}

fn open_chat(name: &str, size: (f32, f32)) -> Harness {
    let mut h = Harness::new(name, size);
    if size.0 < 900.0 {
        h.tap("menu");
    }
    h.tap("bot-b1");
    h.serve();
    h
}

fn question_event(
    session_id: &str,
    message_id: &str,
    call_id: &str,
    question: &str,
    options: Vec<QuestionOption>,
    multi: bool,
) -> Value {
    let opts: Vec<Value> = options
        .into_iter()
        .map(|o| {
            json!({
                "label": o.label,
                "description": o.description,
                "recommended": o.recommended,
            })
        })
        .collect();
    json!({
        "kind": "event",
        "type": "question_requested",
        "session_id": session_id,
        "message_id": message_id,
        "call_id": call_id,
        "question": question,
        "options": opts,
        "multi": multi,
    })
}

#[test]
fn single_and_multi_choice_with_recommended_free_text_and_disabled_button() {
    let mut fx = FixtureWs::start();
    let mut h = open_chat("prompts_q_choices", (1280.0, 860.0));
    h.rt.update(|s, _| fx.bind_to(s));

    // 1. Single choice with recommended option pre-selected.
    fx.send_server(question_event(
        "s1",
        "m-q1",
        "call-q1",
        "Which pot?",
        vec![
            QuestionOption {
                label: "Clay".into(),
                description: "Breathable".into(),
                recommended: false,
            },
            QuestionOption {
                label: "Terracotta".into(),
                description: "Classic".into(),
                recommended: true,
            },
        ],
        false,
    ));
    h.rt.update(|s, _| fx.drain_to(s));
    h.rt.frame(0.0);
    assert!(h.rt.presented("prompt-question-call-q1").is_some());

    // Submit recommended option ("Terracotta").
    h.tap("prompt-q-submit");
    let cmd = fx.read_command();
    assert_eq!(
        cmd,
        json!({
            "command": "answer_question",
            "session_id": "s1",
            "message_id": "m-q1",
            "call_id": "call-q1",
            "answer": "Selected options:\n- Terracotta"
        })
    );
    h.rt.frame(0.0);
    assert!(h.rt.presented("prompt-question-call-q1").is_none());

    // 2. Multi choice with recommended + another option + free text.
    fx.send_server(question_event(
        "s1",
        "m-q2",
        "call-q2",
        "Pick fertilizers",
        vec![
            QuestionOption {
                label: "Compost".into(),
                description: "".into(),
                recommended: true,
            },
            QuestionOption {
                label: "Kelp".into(),
                description: "Trace minerals".into(),
                recommended: false,
            },
        ],
        true,
    ));
    h.rt.update(|s, _| fx.drain_to(s));
    h.rt.frame(0.0);

    // Toggle "Kelp" on, and type free text.
    h.tap("prompt-q-opt-1");
    h.rt.update(|s, _| {
        s.chats
            .get_mut("s1")
            .unwrap()
            .question_draft
            .as_mut()
            .unwrap()
            .free_text = rune::TextEdit::new("  light dose  ");
    });
    h.rt.frame(0.0);
    h.tap("prompt-q-submit");
    let cmd = fx.read_command();
    assert_eq!(
        cmd,
        json!({
            "command": "answer_question",
            "session_id": "s1",
            "message_id": "m-q2",
            "call_id": "call-q2",
            "answer": "Selected options:\n- Compost\n- Kelp\n\nFree-text answer:\nlight dose"
        })
    );

    // 3. Free text only, and disabled button when empty.
    fx.send_server(question_event(
        "s1",
        "m-q3",
        "call-q3",
        "Any notes?",
        vec![QuestionOption {
            label: "Skip".into(),
            description: "".into(),
            recommended: false,
        }],
        false,
    ));
    h.rt.update(|s, _| fx.drain_to(s));
    h.rt.frame(0.0);

    // Disabled button: tapping does not send or clear the card.
    h.tap("prompt-q-submit");
    fx.assert_no_command();
    assert!(h.rt.presented("prompt-question-call-q3").is_some());

    // Type free text only and submit via .on_submit (Enter in text_input).
    h.click("prompt-q-input-call-q3");
    h.key(Key::Text("Water weekly".into()));
    h.key(Key::Enter);
    let cmd = fx.read_command();
    assert_eq!(
        cmd,
        json!({
            "command": "answer_question",
            "session_id": "s1",
            "message_id": "m-q3",
            "call_id": "call-q3",
            "answer": "Free-text answer:\nWater weekly"
        })
    );
}

#[test]
fn permission_decisions_subagent_two_requests_and_double_press() {
    let mut fx = FixtureWs::start();
    let mut h = open_chat("prompts_perm_all", (1280.0, 860.0));
    h.rt.update(|s, _| fx.bind_to(s));

    // Subagent request (`session_id = child-1`, `prompt_session_id = s1`) + second request at once.
    fx.send_server(json!({
        "kind": "permission_requested",
        "request_id": "req-1",
        "session_id": "child-1",
        "prompt_session_id": "s1",
        "message_id": "m1",
        "call_id": "c1",
        "tool_name": "write",
        "canonical_target": "/etc/hosts",
        "suggested_directory": "/etc",
        "capability": "write"
    }));
    fx.send_server(json!({
        "kind": "permission_requested",
        "request_id": "req-2",
        "session_id": "s1",
        "prompt_session_id": "s1",
        "message_id": "m2",
        "call_id": "c2",
        "tool_name": "create_automation",
        "canonical_target": "daily_water",
        "suggested_directory": "",
        "capability": "automation",
        "detail": "Run every morning at 07:00"
    }));
    h.rt.update(|s, _| {
        fx.drain_until(s, |s| s.chats["s1"].permissions.len() == 2);
    });
    h.rt.frame(0.0);

    // Both cards are visible at once.
    assert!(h.rt.presented("prompt-perm-req-1").is_some());
    assert!(h.rt.presented("prompt-perm-req-2").is_some());

    // Double press on Allow directory for req-1: sends only ONE command, with child-1's session_id!
    h.tap("prompt-p-allow-dir-req-1");
    h.rt.update(|s, _| {
        // Simulate a second press before any server reply arrives.
        s.answer_permission("req-1", PermissionDecision::AllowDirectory);
    });
    let cmd1 = fx.read_command();
    assert_eq!(
        cmd1,
        json!({
            "command": "answer_permission",
            "session_id": "child-1",
            "request_id": "req-1",
            "decision": "allow_directory"
        })
    );
    fx.assert_no_command();

    // Approve once on automation req-2.
    h.tap("prompt-p-allow-once-req-2");
    let cmd2 = fx.read_command();
    assert_eq!(
        cmd2,
        json!({
            "command": "answer_permission",
            "session_id": "s1",
            "request_id": "req-2",
            "decision": "allow_once"
        })
    );

    // Test Deny on a send_telegram request.
    fx.send_server(json!({
        "kind": "permission_requested",
        "request_id": "req-3",
        "session_id": "s1",
        "prompt_session_id": "s1",
        "message_id": "m3",
        "call_id": "c3",
        "tool_name": "send_telegram",
        "canonical_target": "photo.png",
        "suggested_directory": "",
        "capability": "automation",
        "detail": "Send photo.png to Telegram"
    }));
    h.rt.update(|s, _| fx.drain_to(s));
    h.rt.frame(0.0);
    h.tap("prompt-p-deny-req-3");
    let cmd3 = fx.read_command();
    assert_eq!(
        cmd3,
        json!({
            "command": "answer_permission",
            "session_id": "s1",
            "request_id": "req-3",
            "decision": "deny"
        })
    );
}

#[test]
fn no_accidental_approval_by_enter_or_space_unless_focused() {
    let mut fx = FixtureWs::start();
    let mut h = open_chat("prompts_no_accidental", (1280.0, 860.0));
    h.rt.update(|s, _| fx.bind_to(s));

    fx.send_server(json!({
        "kind": "permission_requested",
        "request_id": "req-safe",
        "session_id": "s1",
        "prompt_session_id": "s1",
        "message_id": "m1",
        "call_id": "c1",
        "tool_name": "shell",
        "canonical_target": "/usr/local/bin/rm",
        "suggested_directory": "/usr/local/bin",
        "capability": "write"
    }));
    h.rt.update(|s, _| fx.drain_to(s));
    h.rt.frame(0.0);

    // Focus must NOT be on Allow once / Allow directory when the card appears.
    assert_ne!(
        h.rt.focused_key().as_deref(),
        Some("prompt-p-allow-once-req-safe")
    );
    assert_ne!(
        h.rt.focused_key().as_deref(),
        Some("prompt-p-allow-dir-req-safe")
    );

    // Pressing Enter or Space without focusing the Allow button must NOT send an approval.
    h.rt.key(KeyEvent {
        key: Key::Enter,
        mods: Mods::default(),
    });
    h.rt.key(KeyEvent {
        key: Key::Text(" ".into()),
        mods: Mods::default(),
    });
    fx.assert_no_command();
    assert!(h.rt.presented("prompt-perm-req-safe").is_some());

    // Now explicitly focus Allow once and press Enter: that DOES approve.
    h.rt.update(|_, tx| tx.focus("prompt-p-allow-once-req-safe", true));
    h.rt.frame(0.0);
    h.rt.key(KeyEvent {
        key: Key::Enter,
        mods: Mods::default(),
    });
    let cmd = fx.read_command();
    assert_eq!(cmd["command"], "answer_permission");
    assert_eq!(cmd["decision"], "allow_once");
}

#[test]
fn offline_keeps_card_and_draft_then_sends_when_back_online() {
    let mut fx = FixtureWs::start();
    let mut h = open_chat("prompts_offline", (1280.0, 860.0));
    h.rt.update(|s, _| fx.bind_to(s));

    fx.send_server(question_event(
        "s1",
        "m-off",
        "call-off",
        "Offline question?",
        vec![QuestionOption {
            label: "Yes".into(),
            description: "".into(),
            recommended: false,
        }],
        false,
    ));
    h.rt.update(|s, _| fx.drain_to(s));
    h.rt.frame(0.0);

    // Pick option + type text, then go offline.
    h.tap("prompt-q-opt-0");
    h.rt.update(|s, _| {
        s.chats
            .get_mut("s1")
            .unwrap()
            .question_draft
            .as_mut()
            .unwrap()
            .free_text
            .text = "keep me".into();
        s.live(Incoming::Down);
    });
    h.rt.frame(0.0);

    // Trying to submit while offline keeps the card and draft and sets offline_error.
    h.tap("prompt-q-submit");
    h.rt.frame(0.0);
    assert!(h.rt.presented("prompt-question-call-off").is_some());
    assert!(h.state(|s| s.chats["s1"].question.as_ref().unwrap().offline_error));
    assert_eq!(
        h.state(|s| s.chats["s1"]
            .question_draft
            .as_ref()
            .unwrap()
            .free_text
            .text
            .clone()),
        "keep me"
    );

    // Reconnect and daemon replays the same question; draft is preserved and offline_error clears.
    h.rt.update(|s, _| {
        fx.reconnect(s);
        fx.bind_to(s);
    });
    fx.send_server(question_event(
        "s1",
        "m-off",
        "call-off",
        "Offline question?",
        vec![QuestionOption {
            label: "Yes".into(),
            description: "".into(),
            recommended: false,
        }],
        false,
    ));
    h.rt.update(|s, _| fx.drain_to(s));
    h.rt.frame(0.0);
    assert!(!h.state(|s| s.chats["s1"].question.as_ref().unwrap().offline_error));

    // Now submit succeeds.
    h.tap("prompt-q-submit");
    let cmd = fx.read_command();
    assert_eq!(
        cmd["answer"],
        "Selected options:\n- Yes\n\nFree-text answer:\nkeep me"
    );
}

#[test]
fn draft_kept_across_chat_switch_answered_elsewhere_and_server_switch() {
    let mut fx = FixtureWs::start();
    let mut h = open_chat("prompts_switches", (1280.0, 860.0));
    h.rt.update(|s, _| fx.bind_to(s));

    fx.send_server(question_event(
        "s1",
        "m-sw",
        "call-sw",
        "Switch test?",
        vec![QuestionOption {
            label: "Opt A".into(),
            description: "".into(),
            recommended: false,
        }],
        false,
    ));
    h.rt.update(|s, _| fx.drain_to(s));
    h.rt.frame(0.0);

    h.tap("prompt-q-opt-0");
    h.rt.update(|s, _| {
        s.chats
            .get_mut("s1")
            .unwrap()
            .question_draft
            .as_mut()
            .unwrap()
            .free_text
            .text = "draft across chat".into();
    });

    // Switch to bot-b2 and back to bot-b1.
    h.tap("bot-b2");
    h.serve();
    assert!(h.rt.presented("prompt-question-call-sw").is_none());
    h.tap("bot-b1");
    h.serve();
    assert!(h.rt.presented("prompt-question-call-sw").is_some());
    assert_eq!(
        h.state(|s| s.chats["s1"]
            .question_draft
            .as_ref()
            .unwrap()
            .selected
            .clone()),
        vec![0]
    );
    assert_eq!(
        h.state(|s| s.chats["s1"]
            .question_draft
            .as_ref()
            .unwrap()
            .free_text
            .text
            .clone()),
        "draft across chat"
    );

    // Answered elsewhere: SessionStatusChanged { status: "running" } clears question & draft.
    fx.send_server(json!({
        "kind": "event",
        "type": "session_status_changed",
        "session_id": "s1",
        "status": "running"
    }));
    h.rt.update(|s, _| fx.drain_to(s));
    h.rt.frame(0.0);
    assert!(h.rt.presented("prompt-question-call-sw").is_none());
    assert!(h.state(|s| s.chats["s1"].question_draft.is_none()));

    // Permission answered elsewhere: ToolCompleted clears permission from both parent and child chats.
    h.rt.update(|s, _| {
        s.chats.entry("child-x".into()).or_default();
    });
    fx.send_server(json!({
        "kind": "permission_requested",
        "request_id": "req-elsewhere",
        "session_id": "child-x",
        "prompt_session_id": "s1",
        "message_id": "m9",
        "call_id": "call-x",
        "tool_name": "read",
        "canonical_target": "/tmp/z",
        "suggested_directory": "/tmp",
        "capability": "read"
    }));
    h.rt.update(|s, _| fx.drain_to(s));
    assert_eq!(h.state(|s| s.chats["s1"].permissions.len()), 1);
    assert_eq!(h.state(|s| s.chats["child-x"].permissions.len()), 1);

    fx.send_server(json!({
        "kind": "event",
        "type": "tool_completed",
        "session_id": "child-x",
        "message_id": "m9",
        "call_id": "call-x",
        "is_error": false,
        "output": "ok"
    }));
    h.rt.update(|s, _| fx.drain_to(s));
    assert!(h.state(|s| s.chats["s1"].permissions.is_empty()));
    assert!(h.state(|s| s.chats["child-x"].permissions.is_empty()));

    // Server switch clears all prompt & draft state.
    fx.send_server(question_event(
        "s1",
        "m-srv",
        "call-srv",
        "Before switch",
        vec![],
        false,
    ));
    h.rt.update(|s, _| fx.drain_to(s));
    assert!(h.state(|s| s.chats["s1"].question.is_some()));

    h.rt.update(|s, _| {
        s.servers = ServerList {
            servers: vec![
                Server {
                    id: "srv1".into(),
                    name: "One".into(),
                    base_url: "http://127.0.0.1:1".into(),
                    has_token: false,
                    remember_token: false,
                    extra: Default::default(),
                },
                Server {
                    id: "srv2".into(),
                    name: "Two".into(),
                    base_url: "http://127.0.0.1:2".into(),
                    has_token: false,
                    remember_token: false,
                    extra: Default::default(),
                },
            ],
            selected: Some("srv1".into()),
            extra: Default::default(),
        };
        s.active_server_id = Some("srv1".into());
        s.switch_server_anyway("srv2");
    });
    assert!(h.state(|s| s.chats.is_empty()));
}

#[test]
fn phone_390x844_keyboard_does_not_cover_submit_button() {
    let mut h = open_chat("prompts_phone_kb", (390.0, 844.0));
    h.rt.set_safe_area([47.0, 0.0, 34.0, 0.0]);
    h.rt.update(|s, _| {
        s.live(Incoming::Messages(vec![ServerMessage::Event(
            Event::QuestionRequested {
                session_id: "s1".into(),
                message_id: "m-kb".into(),
                call_id: "call-kb".into(),
                question: "Long question on phone".into(),
                options: (0..10)
                    .map(|i| QuestionOption {
                        label: format!("Option {i}"),
                        description: format!("Description for option {i}"),
                        recommended: i == 0,
                    })
                    .collect(),
                multi: true,
            },
        )]));
    });
    h.rt.frame(0.0);

    h.rt.set_keyboard_inset(300.0);
    h.tap("prompt-q-input-call-kb");
    h.rt.frame(0.016);
    h.rt.frame(0.032);

    let submit = h.rect("prompt-q-submit");
    assert!(
        submit[1] + submit[3] <= 844.0 - 300.0 + 1.0,
        "submit button must stay above 300pt keyboard at 390x844: {submit:?}"
    );
    let composer = h.rect("composer-box");
    assert!(
        composer[1] + composer[3] <= 844.0 - 300.0 + 1.0,
        "composer must stay reachable above keyboard: {composer:?}"
    );
}
