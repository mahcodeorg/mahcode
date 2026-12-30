//! Regression tests for PARITY item 2 review points (written before fixes).

mod frame_support;

use std::net::{TcpListener, TcpStream};
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver};
use std::time::Duration;

use frame_support::Harness;
use mahcode_app::model::socket::{Incoming, Socket};
use mahcode_app::ui::State;
use rune::{Key, TouchPhase};
use serde_json::{Value, json};
use tungstenite::{Message, WebSocket};

const PATIENCE: Duration = Duration::from_secs(5);

struct FixtureWs {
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

fn click_at(h: &mut Harness, x: f32, y: f32) {
    h.rt.touch(1, TouchPhase::Started, x, y, h.clock);
    h.rt.touch(1, TouchPhase::Ended, x, y, h.clock + 0.05);
    h.clock += 0.05;
    h.rt.frame(0.05);
}

fn all_text_under(h: &Harness, key: &str) -> String {
    let all = h.rt.elements();
    let prefix = all
        .iter()
        .find(|e| e.key.as_deref() == Some(key))
        .map(|e| format!("{}/", e.path))
        .unwrap_or_default();
    all.iter()
        .filter(|e| e.path.starts_with(&prefix))
        .filter_map(|e| e.text.as_deref().or(e.label.as_deref()))
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn must_fix_1_shell_and_unknown_capability_show_command_and_no_allow_directory() {
    let mut fx = FixtureWs::start();
    let mut h = open_chat("rev_shell", (1280.0, 860.0));
    h.rt.update(|s, _| fx.bind_to(s));

    fx.send_server(json!({
        "kind": "permission_requested",
        "request_id": "req-shell",
        "session_id": "s1",
        "prompt_session_id": "s1",
        "message_id": "m1",
        "call_id": "c-shell",
        "tool_name": "shell",
        "canonical_target": "/home/demo/workspace",
        "suggested_directory": "/home/demo/workspace",
        "capability": "shell",
        "detail": "rm -rf /home/demo/tmp-build"
    }));
    h.rt.update(|s, _| fx.drain_until(s, |s| !s.chats["s1"].permissions.is_empty()));
    h.rt.frame(0.0);

    assert!(
        h.rt.presented("prompt-p-allow-dir-req-shell").is_none(),
        "shell request must not offer Allow directory"
    );
    assert!(
        h.rt.presented("prompt-p-allow-once-req-shell").is_some(),
        "shell request must offer Approve once"
    );
    let joined = all_text_under(&h, "prompt-perm-req-shell");
    assert!(
        joined.contains("wants to run a command"),
        "expected 'wants to run a command', got: {joined}"
    );
    assert!(
        joined.contains("rm -rf /home/demo/tmp-build"),
        "expected shell command detail, got: {joined}"
    );

    // Unknown capability: shows raw capability name, detail, target, and no Allow directory.
    fx.send_server(json!({
        "kind": "permission_requested",
        "request_id": "req-unk",
        "session_id": "s1",
        "prompt_session_id": "s1",
        "message_id": "m2",
        "call_id": "c-unk",
        "tool_name": "fetch",
        "canonical_target": "https://example.com",
        "suggested_directory": "",
        "capability": "network_access",
        "detail": "GET /status"
    }));
    h.rt.update(|s, _| fx.drain_until(s, |s| s.chats["s1"].permissions.len() == 2));
    h.rt.frame(0.0);
    assert!(
        h.rt.presented("prompt-p-allow-dir-req-unk").is_none(),
        "unknown capability must not offer Allow directory"
    );
    let joined = all_text_under(&h, "prompt-perm-req-unk");
    assert!(
        joined.contains("network_access"),
        "expected raw capability name 'network_access', got: {joined}"
    );
}

#[test]
fn must_fix_2_question_submit_key_and_actions_bound_to_call_id() {
    let mut fx = FixtureWs::start();
    let mut h = open_chat("rev_call_id", (1280.0, 860.0));
    h.rt.update(|s, _| fx.bind_to(s));

    fx.send_server(json!({
        "kind": "event",
        "type": "question_requested",
        "session_id": "s1",
        "message_id": "m1",
        "call_id": "call-A",
        "question": "Question A?",
        "options": [{"label": "Alpha", "description": "", "recommended": true}],
        "multi": false
    }));
    h.rt.update(|s, _| fx.drain_until(s, |s| s.chats["s1"].question.is_some()));
    h.rt.frame(0.0);

    // Keys must include call_id so a replaced question gets a new identity.
    assert!(
        h.rt.presented("prompt-q-submit-call-A").is_some(),
        "submit button key must include call_id"
    );
    assert!(
        h.rt.presented("prompt-q-opt-call-A-0").is_some(),
        "option key must include call_id"
    );
}

#[test]
fn must_fix_3_double_click_at_same_spot_does_not_approve_second_request() {
    let mut fx = FixtureWs::start();
    let mut h = open_chat("rev_double_click", (1280.0, 860.0));
    h.rt.update(|s, _| fx.bind_to(s));

    for (rid, cid) in [("req-1", "c1"), ("req-2", "c2")] {
        fx.send_server(json!({
            "kind": "permission_requested",
            "request_id": rid,
            "session_id": "s1",
            "prompt_session_id": "s1",
            "message_id": "m1",
            "call_id": cid,
            "tool_name": "write",
            "canonical_target": "/home/demo/out.txt",
            "suggested_directory": "/home/demo",
            "capability": "write"
        }));
    }
    h.rt.update(|s, _| fx.drain_until(s, |s| s.chats["s1"].permissions.len() == 2));
    h.rt.frame(0.0);

    // Advance clock past initial 500ms guard so req-1 can be approved.
    h.clock += 0.6;
    h.rt.frame(0.6);
    h.rt.update(|s, _| {
        // Ensure poll_clock synced clock_now in headless harness.
        let _ = s;
    });

    let r = h.rect("prompt-p-allow-once-req-2");
    let (x, y) = (r[0] + r[2] / 2.0, r[1] + 6.0);
    click_at(&mut h, x, y);

    let cmd1 = fx.read_command();
    assert_eq!(cmd1["request_id"], "req-2");

    // 100ms later, req-1 has slid down under (x, y): clicking at the same spot must NOT approve req-1!
    h.clock += 0.1;
    h.rt.frame(0.1);
    let r1 = h.rect("prompt-p-allow-once-req-1");
    assert!(
        x >= r1[0] && x <= r1[0] + r1[2] && y >= r1[1] && y <= r1[1] + r1[3],
        "req-1 button {r1:?} did not slide under ({x}, {y}) (was {r:?})"
    );
    click_at(&mut h, x, y);
    fx.assert_no_command();
    assert_eq!(
        h.state(|s| s.chats["s1"].permissions.len()),
        1,
        "req-1 must still be pending after double click 100ms apart"
    );

    // After the 500ms pause, clicking at (x, y) DOES approve req-1.
    h.clock += 0.5;
    h.rt.frame(0.5);
    click_at(&mut h, x, y);
    let cmd2 = fx.read_command();
    assert_eq!(cmd2["request_id"], "req-1");
}

#[test]
fn must_fix_4_parent_turn_completed_keeps_subagent_permission() {
    let mut fx = FixtureWs::start();
    let mut h = open_chat("rev_turn_completed", (1280.0, 860.0));
    h.rt.update(|s, _| {
        fx.bind_to(s);
        s.chats.entry("child-1".into()).or_default();
    });

    fx.send_server(json!({
        "kind": "permission_requested",
        "request_id": "req-own",
        "session_id": "s1",
        "prompt_session_id": "s1",
        "message_id": "m1",
        "call_id": "c-own",
        "tool_name": "read",
        "canonical_target": "/home/demo/a",
        "suggested_directory": "/home/demo",
        "capability": "read"
    }));
    fx.send_server(json!({
        "kind": "permission_requested",
        "request_id": "req-sub",
        "session_id": "child-1",
        "prompt_session_id": "s1",
        "message_id": "m2",
        "call_id": "c-sub",
        "tool_name": "write",
        "canonical_target": "/home/demo/b",
        "suggested_directory": "/home/demo",
        "capability": "write"
    }));
    h.rt.update(|s, _| fx.drain_until(s, |s| s.chats["s1"].permissions.len() == 2));

    // Parent turn completes: only req-own (session_id == "s1") is cleared; req-sub stays!
    fx.send_server(json!({
        "kind": "event",
        "type": "turn_completed",
        "session_id": "s1"
    }));
    h.rt.update(|s, _| fx.drain_until(s, |s| s.chats["s1"].permissions.len() == 1));
    assert_eq!(
        h.state(|s| s.chats["s1"].permissions[0].request_id.clone()),
        "req-sub"
    );
    assert_eq!(h.state(|s| s.chats["child-1"].permissions.len()), 1);

    // Child turn completes: req-sub is cleared from BOTH parent and child!
    fx.send_server(json!({
        "kind": "event",
        "type": "turn_completed",
        "session_id": "child-1"
    }));
    h.rt.update(|s, _| fx.drain_until(s, |s| s.chats["s1"].permissions.is_empty()));
    assert!(h.state(|s| s.chats["child-1"].permissions.is_empty()));
}

#[test]
fn must_fix_5_asked_something_does_not_flash_after_answering() {
    let mut fx = FixtureWs::start();
    let mut h = open_chat("rev_no_flash", (1280.0, 860.0));
    h.rt.update(|s, _| {
        fx.bind_to(s);
        if let Some(b) = s.bots.iter_mut().find(|b| b.id == "b1") {
            b.attention = Some("question".into());
        }
    });

    fx.send_server(json!({
        "kind": "event",
        "type": "question_requested",
        "session_id": "s1",
        "message_id": "m1",
        "call_id": "q-flash",
        "question": "Ready?",
        "options": [{"label": "Yes", "description": "", "recommended": true}],
        "multi": false
    }));
    h.rt.update(|s, _| fx.drain_until(s, |s| s.chats["s1"].question.is_some()));
    h.rt.frame(0.0);
    h.clock += 0.6;
    h.rt.frame(0.6);

    h.tap("prompt-q-submit-q-flash");
    let _ = fx.read_command();
    h.rt.frame(0.0);

    // Immediately after answering (before Request::Bots returns), the fallback "ask" card must NOT flash!
    assert!(
        h.rt.presented("ask").is_none(),
        "fallback 'asked something' card must not flash right after answering"
    );
}

#[test]
fn must_fix_6_enter_in_question_text_field_inserts_newline_and_does_not_send() {
    let mut fx = FixtureWs::start();
    let mut h = open_chat("rev_enter_newline", (1280.0, 860.0));
    h.rt.update(|s, _| fx.bind_to(s));

    fx.send_server(json!({
        "kind": "event",
        "type": "question_requested",
        "session_id": "s1",
        "message_id": "m1",
        "call_id": "q-nl",
        "question": "Notes?",
        "options": [{"label": "Default", "description": "", "recommended": true}],
        "multi": false
    }));
    h.rt.update(|s, _| fx.drain_until(s, |s| s.chats["s1"].question.is_some()));
    h.rt.frame(0.0);

    h.click("prompt-q-input-q-nl");
    h.key(Key::Text("line 1".into()));
    h.key(Key::Enter);
    h.key(Key::Text("line 2".into()));

    // Enter must NOT have sent the answer!
    fx.assert_no_command();
    assert!(h.state(|s| s.chats["s1"].question.is_some()));
    assert_eq!(
        h.state(|s| s.chats["s1"]
            .question_draft
            .as_ref()
            .unwrap()
            .free_text
            .text
            .clone()),
        "line 1\nline 2"
    );
}
