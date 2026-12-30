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
        server.set_nonblocking(true).unwrap();
        let stream = accept_fixture(&server);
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

    fn drain_until(&mut self, state: &mut State, pred: impl Fn(&State) -> bool) {
        while !pred(state) {
            let inc = self.heard.recv_timeout(PATIENCE).unwrap();
            state.live(inc);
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
        let stream = accept_fixture(&self.server);
        self.peer = tungstenite::accept(stream).unwrap();
        assert_eq!(self.heard.recv_timeout(PATIENCE).unwrap(), Incoming::Up);
        state.live(Incoming::Up);
        let watch = self.read_command();
        assert_eq!(watch["command"], "watch");
    }
}

fn accept_fixture(server: &TcpListener) -> TcpStream {
    let start = std::time::Instant::now();
    let stream = loop {
        match server.accept() {
            Ok((stream, _)) => break stream,
            Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                assert!(start.elapsed() < PATIENCE, "fixture socket did not connect");
                std::thread::sleep(Duration::from_millis(5));
            }
            Err(err) => panic!("fixture socket accept failed: {err}"),
        }
    };
    stream.set_nonblocking(false).unwrap();
    stream.set_read_timeout(Some(PATIENCE)).unwrap();
    stream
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

fn pass_guard(h: &mut Harness) {
    std::thread::sleep(Duration::from_millis(550));
    h.clock += 0.6;
    h.rt.frame(0.6);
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
fn single_choice_with_recommended_submits_exact_payload() {
    let mut fx = FixtureWs::start();
    let mut h = open_chat("p_single", (1280.0, 860.0));
    h.rt.update(|s, _| fx.bind_to(s));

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
    h.rt.update(|s, _| fx.drain_until(s, |s| s.chats["s1"].question.is_some()));
    pass_guard(&mut h);
    assert!(h.rt.presented("prompt-question-call-q1").is_some());

    h.tap("prompt-q-submit-call-q1");
    assert_eq!(
        fx.read_command(),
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
}

#[test]
fn multi_choice_with_recommended_and_free_text_submits_both() {
    let mut fx = FixtureWs::start();
    let mut h = open_chat("p_multi_both", (1280.0, 860.0));
    h.rt.update(|s, _| fx.bind_to(s));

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
    h.rt.update(|s, _| fx.drain_until(s, |s| s.chats["s1"].question.is_some()));
    pass_guard(&mut h);

    h.tap("prompt-q-opt-call-q2-1");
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
    h.tap("prompt-q-submit-call-q2");
    assert_eq!(
        fx.read_command(),
        json!({
            "command": "answer_question",
            "session_id": "s1",
            "message_id": "m-q2",
            "call_id": "call-q2",
            "answer": "Selected options:\n- Compost\n- Kelp\n\nFree-text answer:\nlight dose"
        })
    );
}

#[test]
fn disabled_submit_button_ignores_press_and_free_text_only_submits() {
    let mut fx = FixtureWs::start();
    let mut h = open_chat("p_free_text", (1280.0, 860.0));
    h.rt.update(|s, _| fx.bind_to(s));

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
    h.rt.update(|s, _| fx.drain_until(s, |s| s.chats["s1"].question.is_some()));
    pass_guard(&mut h);

    h.tap("prompt-q-submit-call-q3");
    fx.assert_no_command();
    assert!(h.rt.presented("prompt-question-call-q3").is_some());

    h.click("prompt-q-input-call-q3");
    h.key(Key::Text("Water weekly".into()));
    h.tap("prompt-q-submit-call-q3");
    assert_eq!(
        fx.read_command(),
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
fn subagent_permission_sends_child_session_id_and_double_press_sends_once() {
    let mut fx = FixtureWs::start();
    let mut h = open_chat("p_subagent", (1280.0, 860.0));
    h.rt.update(|s, _| fx.bind_to(s));

    fx.send_server(json!({
        "kind": "permission_requested",
        "request_id": "req-1",
        "session_id": "child-1",
        "prompt_session_id": "s1",
        "message_id": "m1",
        "call_id": "c1",
        "tool_name": "write",
        "canonical_target": "/home/demo/hosts",
        "suggested_directory": "/home/demo",
        "capability": "write"
    }));
    h.rt.update(|s, _| fx.drain_until(s, |s| s.chats["s1"].permissions.len() == 1));
    pass_guard(&mut h);

    h.tap("prompt-p-allow-dir-req-1");
    h.rt.update(|s, _| {
        s.answer_permission("s1", "req-1", PermissionDecision::AllowDirectory);
    });
    assert_eq!(
        fx.read_command(),
        json!({
            "command": "answer_permission",
            "session_id": "child-1",
            "request_id": "req-1",
            "decision": "allow_directory"
        })
    );
    fx.assert_no_command();
}

#[test]
fn two_permission_requests_show_together_and_automation_approves_once() {
    let mut fx = FixtureWs::start();
    let mut h = open_chat("p_two", (1280.0, 860.0));
    h.rt.update(|s, _| fx.bind_to(s));

    fx.send_server(json!({
        "kind": "permission_requested",
        "request_id": "req-1",
        "session_id": "s1",
        "prompt_session_id": "s1",
        "message_id": "m1",
        "call_id": "c1",
        "tool_name": "write",
        "canonical_target": "/home/demo/x",
        "suggested_directory": "/home/demo",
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
    h.rt.update(|s, _| fx.drain_until(s, |s| s.chats["s1"].permissions.len() == 2));
    pass_guard(&mut h);

    assert!(h.rt.presented("prompt-perm-req-1").is_some());
    assert!(h.rt.presented("prompt-perm-req-2").is_some());

    h.tap("prompt-p-allow-once-req-2");
    assert_eq!(
        fx.read_command(),
        json!({
            "command": "answer_permission",
            "session_id": "s1",
            "request_id": "req-2",
            "decision": "allow_once"
        })
    );
}

#[test]
fn send_telegram_permission_deny_sends_exact_payload() {
    let mut fx = FixtureWs::start();
    let mut h = open_chat("p_telegram_deny", (1280.0, 860.0));
    h.rt.update(|s, _| fx.bind_to(s));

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
    h.rt.update(|s, _| fx.drain_until(s, |s| s.chats["s1"].permissions.len() == 1));
    h.rt.frame(0.0);

    h.tap("prompt-p-deny-req-3");
    assert_eq!(
        fx.read_command(),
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
    let mut h = open_chat("p_no_accidental", (1280.0, 860.0));
    h.rt.update(|s, _| fx.bind_to(s));

    fx.send_server(json!({
        "kind": "permission_requested",
        "request_id": "req-safe",
        "session_id": "s1",
        "prompt_session_id": "s1",
        "message_id": "m1",
        "call_id": "c1",
        "tool_name": "write",
        "canonical_target": "/home/demo/rm",
        "suggested_directory": "/home/demo",
        "capability": "write"
    }));
    h.rt.update(|s, _| fx.drain_until(s, |s| s.chats["s1"].permissions.len() == 1));
    pass_guard(&mut h);

    assert_ne!(
        h.rt.focused_key().as_deref(),
        Some("prompt-p-allow-once-req-safe")
    );
    assert_ne!(
        h.rt.focused_key().as_deref(),
        Some("prompt-p-allow-dir-req-safe")
    );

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
fn offline_keeps_card_and_draft_then_sends_after_reconnect() {
    let mut fx = FixtureWs::start();
    let mut h = open_chat("p_offline", (1280.0, 860.0));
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
    h.rt.update(|s, _| fx.drain_until(s, |s| s.chats["s1"].question.is_some()));
    pass_guard(&mut h);

    h.tap("prompt-q-opt-call-off-0");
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

    h.tap("prompt-q-submit-call-off");
    h.rt.frame(0.0);
    assert!(h.rt.presented("prompt-question-call-off").is_some());
    assert!(h.state(|s| s.chats["s1"].question.as_ref().unwrap().offline_error));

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
    h.rt.update(|s, _| fx.drain_until(s, |s| s.chats["s1"].question.is_some()));
    pass_guard(&mut h);
    assert!(!h.state(|s| s.chats["s1"].question.as_ref().unwrap().offline_error));

    h.tap("prompt-q-submit-call-off");
    let cmd = fx.read_command();
    assert_eq!(
        cmd["answer"],
        "Selected options:\n- Yes\n\nFree-text answer:\nkeep me"
    );
}

#[test]
fn draft_kept_across_chat_switch() {
    let mut fx = FixtureWs::start();
    let mut h = open_chat("p_chat_switch", (1280.0, 860.0));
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
    h.rt.update(|s, _| fx.drain_until(s, |s| s.chats["s1"].question.is_some()));
    h.rt.frame(0.0);

    h.tap("prompt-q-opt-call-sw-0");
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
}

#[test]
fn answered_elsewhere_clears_question_and_subagent_permission() {
    let mut fx = FixtureWs::start();
    let mut h = open_chat("p_elsewhere", (1280.0, 860.0));
    h.rt.update(|s, _| {
        fx.bind_to(s);
        s.chats.entry("child-x".into()).or_default();
    });

    fx.send_server(question_event(
        "s1",
        "m-sw",
        "call-sw",
        "Switch test?",
        vec![],
        false,
    ));
    h.rt.update(|s, _| fx.drain_until(s, |s| s.chats["s1"].question.is_some()));

    fx.send_server(json!({
        "kind": "event",
        "type": "session_status_changed",
        "session_id": "s1",
        "status": "running"
    }));
    h.rt.update(|s, _| fx.drain_until(s, |s| s.chats["s1"].question.is_none()));
    assert!(h.state(|s| s.chats["s1"].question_draft.is_none()));

    fx.send_server(json!({
        "kind": "permission_requested",
        "request_id": "req-elsewhere",
        "session_id": "child-x",
        "prompt_session_id": "s1",
        "message_id": "m9",
        "call_id": "call-x",
        "tool_name": "read",
        "canonical_target": "/home/demo/z",
        "suggested_directory": "/home/demo",
        "capability": "read"
    }));
    h.rt.update(|s, _| fx.drain_until(s, |s| s.chats["s1"].permissions.len() == 1));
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
    h.rt.update(|s, _| fx.drain_until(s, |s| s.chats["s1"].permissions.is_empty()));
    assert!(h.state(|s| s.chats["child-x"].permissions.is_empty()));
}

#[test]
fn server_switch_drops_all_prompts_and_drafts() {
    let mut fx = FixtureWs::start();
    let mut h = open_chat("p_srv_switch", (1280.0, 860.0));
    h.rt.update(|s, _| fx.bind_to(s));

    fx.send_server(question_event(
        "s1",
        "m-srv",
        "call-srv",
        "Before switch",
        vec![],
        false,
    ));
    h.rt.update(|s, _| fx.drain_until(s, |s| s.chats["s1"].question.is_some()));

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
fn phone_390x844_ten_options_and_keyboard_keep_submit_visible_without_scrolling() {
    let mut h = open_chat("p_phone_kb", (390.0, 844.0));
    h.rt.set_safe_area([47.0, 0.0, 34.0, 0.0]);
    h.rt.update(|s, _| {
        s.live(Incoming::Messages(vec![ServerMessage::Event(
            Event::QuestionRequested {
                session_id: "s1".into(),
                message_id: "m-kb".into(),
                call_id: "call-kb".into(),
                question: "A long question with ten options on a 390px phone screen that should scroll above the submit button.".into(),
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

    // Without keyboard: submit button is visible without scrolling.
    let submit_closed = h.rect("prompt-q-submit-call-kb");
    assert!(
        submit_closed[3] > 0.0 && submit_closed[1] + submit_closed[3] < 844.0,
        "submit button must be visible without scrolling: {submit_closed:?}"
    );

    // With keyboard open: submit button and composer stay above 300pt keyboard.
    h.rt.set_keyboard_inset(300.0);
    h.rt.frame(0.016);
    h.rt.frame(0.032);

    let submit = h.rect("prompt-q-submit-call-kb");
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
