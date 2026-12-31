//! The view in Rune's headless runtime, with made-up chats. No window is opened.

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::mpsc::{self, Receiver};

use mahcode_app::loader;
use mahcode_app::model::socket::Incoming;
use mahcode_app::model::source::Source;
use mahcode_app::model::wire::{Command, Event, ServerMessage};
use mahcode_app::ui::{self, Request, State};
use rune::{App, AppSpec, Env, Ime, Key, KeyEvent, Mods, Runtime};
use serde_json::json;

const WIDE: (f32, f32) = (1200.0, 800.0);
const PHONE: (f32, f32) = (390.0, 760.0);

fn write(name: &str, messages: serde_json::Value) -> Source {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    std::fs::create_dir_all(&dir).unwrap();
    let bots = json!([
        {"id": "b1", "session_id": "s1", "name": "Gardener", "description": "Looks after plants",
         "icon": "avatar:201", "status": "idle"},
        {"id": "b2", "session_id": "s2", "name": "Cook", "icon": "icon:coffee",
         "color": "amber", "status": "running", "unread": true}
    ]);
    std::fs::write(dir.join("bots.json"), bots.to_string()).unwrap();
    std::fs::write(dir.join("m_s1.json"), messages.to_string()).unwrap();
    Source::Fixtures(dir)
}

fn fixtures(name: &str) -> Source {
    // 150 messages: the latest page, then two older ones.
    let messages: Vec<_> = (0..150)
        .map(|i| {
            let role = if i % 2 == 0 { "user" } else { "assistant" };
            json!({
                "id": format!("m{i:03}"), "role": role,
                "content": format!("Message number {i}.\n\nA second paragraph, so rows are tall."),
                "created_at": "2026-03-01T10:00:00Z",
                "tool_calls": if i == 149 {
                    json!([{"id": "t", "tool_name": "read", "arguments": {"path": "a.txt"},
                            "result": "contents"}])
                } else {
                    json!([])
                }
            })
        })
        .collect();
    write(name, json!(messages))
}

struct Harness {
    rt: Runtime<State>,
    requests: Receiver<Request>,
    source: Source,
    time: f64,
}

impl Harness {
    fn new(name: &str, size: (f32, f32)) -> Harness {
        Harness::over(fixtures(name), size)
    }

    fn over(source: Source, size: (f32, f32)) -> Harness {
        let (send, requests) = mpsc::channel();
        let mut state = State::new(source.name(), send);
        state.retry();
        loader::serve_pending(&mut state, &requests, &source);
        let mut spec = AppSpec::without_init("test", size, ui::view);
        spec.poll = Some(ui::poll);
        let rt = App::new(spec)
            .init(move || state)
            .headless_runtime(size, Env::new(true, 1.0));
        let mut harness = Harness {
            rt,
            requests,
            source,
            time: 0.0,
        };
        harness.settle();
        harness
    }

    /// Runs frames until motion and follow-up commits are done. Requests stay queued.
    fn settle(&mut self) {
        for _ in 0..90 {
            self.time += 1.0 / 60.0;
            self.rt.frame(1.0 / 60.0);
        }
    }

    fn serve(&mut self) -> Vec<Request> {
        let asked: Vec<Request> = self.requests.try_iter().collect();
        for request in &asked {
            if let Some(reply) = loader::fetch(&self.source, request.clone()) {
                self.rt.update(|state, _| state.apply(reply));
            }
        }
        self.settle();
        asked
    }

    fn open(&mut self, key: &str) {
        self.rt.click(key);
        self.settle();
    }

    /// The laid-out top and bottom of an element on screen.
    fn span(&self, key: &str) -> Option<(f32, f32)> {
        self.rt.presented(key).map(|(r, _)| (r[1], r[1] + r[3]))
    }
}

#[test]
fn selecting_a_bot_opens_its_chat_at_the_bottom() {
    let mut h = Harness::new("open-bottom", WIDE);
    h.open("bot-b1");
    assert_eq!(
        h.serve(),
        [
            Request::Branch {
                seq: 1,
                session_id: "s1".into()
            },
            Request::SessionPermission {
                session_id: "s1".into()
            },
            Request::HandoffRecord {
                session_id: "s1".into()
            },
            Request::Messages {
                session_id: "s1".into(),
                before: None
            },
            Request::Processes {
                session_id: "s1".into()
            }
        ]
    );

    let viewport = h.span("chat-s1").expect("chat is shown");
    let last = h.span("m149").expect("the newest row is mounted");
    assert!(
        last.1 <= viewport.1 + 0.5 && last.1 > viewport.1 - 60.0,
        "{last:?} {viewport:?}"
    );
    assert!(h.span("m090").is_none_or(|(_, bottom)| bottom < viewport.0));
    assert!(
        h.requests.try_recv().is_err(),
        "nothing older is asked for at the bottom"
    );
}

#[test]
fn loading_older_messages_keeps_the_visible_message_in_place() {
    let mut h = Harness::new("older", WIDE);
    h.open("bot-b1");
    h.serve();

    let (x, y) = h.rt.find("chat-s1").unwrap();
    let mut asked = Vec::new();
    for _ in 0..200 {
        h.rt.wheel(x, y, 200.0);
        h.settle();
        asked = h.requests.try_iter().collect::<Vec<_>>();
        if !asked.is_empty() {
            break;
        }
    }
    let older = Request::Messages {
        session_id: "s1".into(),
        before: Some("m090".into()),
    };
    assert_eq!(
        asked,
        std::slice::from_ref(&older),
        "one request, for the page before the oldest"
    );

    let viewport = h.span("chat-s1").unwrap();
    let anchor = (90..150)
        .map(|i| format!("m{i:03}"))
        .find(|key| h.span(key).is_some_and(|(top, _)| top >= viewport.0))
        .expect("a message is visible");
    let before = h.span(&anchor).unwrap().0;

    let reply = loader::fetch(&h.source, older).unwrap();
    h.rt.update(|state, _| state.apply(reply));
    h.settle();

    assert_eq!(h.rt.state.chat().unwrap().transcript.messages.len(), 120);
    let after = h
        .span(&anchor)
        .expect("the same message is still mounted")
        .0;
    assert!(
        (after - before).abs() < 1.0,
        "{anchor} moved from {before} to {after}"
    );
}

#[test]
fn a_turn_opens_to_its_tool_cards_without_moving() {
    let mut h = Harness::new("tool", WIDE);
    h.open("bot-b1");
    h.serve();
    assert!(h.span("m149:t").is_none(), "folded");
    let before = h.span("fold-turn:m149").expect("the Worked line").0;
    h.open("fold-turn:m149");
    let after = h.span("fold-turn:m149").unwrap().0;
    assert!(
        (after - before).abs() < 1.0,
        "moved from {before} to {after}"
    );
    let closed = h.span("m149:t").expect("the tool card");

    h.open("line-m149:t");
    assert!(h.rt.state.expanded.contains("m149:t"));
    let opened = h.span("m149:t").unwrap();
    assert!(
        opened.1 - opened.0 > closed.1 - closed.0 + 40.0,
        "{closed:?} {opened:?}"
    );
}

#[test]
fn opening_a_card_holds_its_top_in_place() {
    let report = "A line of the report that is long enough to need clamping.\n\n".repeat(12);
    let source = write(
        "card",
        json!([
            {"id": "w", "role": "user", "created_at": "2026-03-01T10:00:00Z",
             "content": format!("[worker \"W\" (abcdef123456) finished: completed]\n{report}")},
            {"id": "a", "role": "assistant", "content": "Noted.",
             "created_at": "2026-03-01T10:01:00Z"}
        ]),
    );
    let mut h = Harness::over(source, WIDE);
    h.open("bot-b1");
    h.serve();
    let before = h.span("card-w").expect("the card");
    h.open("more-w");
    let after = h.span("card-w").expect("still there");
    assert!(
        after.1 - after.0 > before.1 - before.0 + 100.0,
        "{before:?} {after:?}"
    );
    assert!((after.0 - before.0).abs() < 1.0, "{before:?} {after:?}");
}

#[test]
fn the_narrow_layout_switches_between_the_menu_drawer_and_chat() {
    let mut h = Harness::new("narrow", PHONE);
    assert!(h.rt.find("bot-b1").is_none(), "the menu is shut");
    h.open("menu");
    assert!(h.rt.find("bot-b1").is_some());
    assert!(h.rt.find("draft").is_none(), "the menu alone");

    h.open("bot-b1");
    h.serve();
    assert!(h.rt.find("draft").is_some());
    assert!(h.rt.find("bot-b1").is_none(), "the chat alone");

    h.open("menu");
    assert!(h.rt.find("bot-b1").is_some());
}

#[test]
fn the_wide_layout_shows_both() {
    let mut h = Harness::new("wide", WIDE);
    h.open("bot-b2");
    h.serve();
    assert!(h.rt.find("bot-b1").is_some() && h.rt.find("draft").is_some());
    assert!(h.rt.find("back").is_none());
}

#[test]
fn an_unreachable_daemon_is_said_and_retried() {
    let (send, requests) = mpsc::channel();
    let source = Source::Fixtures(PathBuf::from("/nonexistent-mahcode"));
    let mut state = State::new(source.name(), send);
    state.retry();
    loader::serve_pending(&mut state, &requests, &source);
    let spec = AppSpec::without_init("test", WIDE, ui::view);
    let mut rt = App::new(spec)
        .init(move || state)
        .headless_runtime(WIDE, Env::new(false, 1.0));
    rt.frame(0.0);
    rt.click("retry");
    rt.frame(1.0 / 60.0);
    assert_eq!(requests.try_recv(), Ok(Request::Bots));
}

#[test]
fn typing_and_return_send_and_the_follow_button_comes_back_to_the_end() {
    let mut h = Harness::new("send", WIDE);
    let sent = Rc::new(RefCell::new(Vec::new()));
    let wire = sent.clone();
    h.rt.update(|state, _| {
        state.link = Some(Box::new(move |c| wire.borrow_mut().push(c)));
        state.live(Incoming::Up);
    });
    h.open("bot-b1");
    h.serve();
    sent.borrow_mut().clear();

    h.open("draft");
    assert!(h.rt.state.composer_focused);
    h.rt.ime(Ime::Commit("first".into()));
    h.rt.key(KeyEvent {
        key: Key::Enter,
        mods: Mods {
            shift: true,
            ..Mods::default()
        },
    });
    h.rt.ime(Ime::Commit("second".into()));
    h.settle();
    assert_eq!(h.rt.state.draft.text, "first\nsecond");
    assert!(sent.borrow().is_empty());

    // Read further up, then send: the view comes to the new message.
    let (x, y) = h.rt.find("chat-s1").unwrap();
    for _ in 0..5 {
        h.rt.wheel(x, y, 300.0);
        h.settle();
    }
    h.open("draft");
    h.rt.key(KeyEvent {
        key: Key::Enter,
        mods: Mods::default(),
    });
    h.settle();
    assert_eq!(h.rt.state.draft.text, "");
    assert!(h.rt.state.composer_focused, "typing goes on after sending");
    let id = match sent.borrow().last() {
        Some(Command::SendMessage {
            content,
            message_id,
            ..
        }) => {
            assert_eq!(content, "first\nsecond");
            message_id.clone()
        }
        other => panic!("not sent: {other:?}"),
    };
    let viewport = h.span("chat-s1").unwrap();
    let row = h.span(&id).expect("the sent message is mounted");
    assert!(row.1 <= viewport.1 + 0.5, "{row:?} {viewport:?}");
    assert!(h.rt.find("stop").is_some(), "an empty box offers Stop");

    for _ in 0..5 {
        h.rt.wheel(x, y, 300.0);
        h.settle();
    }
    assert!(h.rt.find("jump").is_none(), "nothing new arrived yet");
    h.rt.update(|state, _| {
        state.live(Incoming::Messages(vec![ServerMessage::Event(
            Event::TokenDelta {
                session_id: "s1".into(),
                message_id: "reply".into(),
                delta: "An answer.".into(),
            },
        )]))
    });
    h.settle();
    assert!(h.span("reply").is_none_or(|(top, _)| top > viewport.1));
    h.open("jump");
    let viewport = h.span("chat-s1").unwrap();
    let reply = h.span("reply").expect("at the end");
    assert!(reply.1 <= viewport.1 + 0.5, "{reply:?} {viewport:?}");
    assert!(h.rt.find("jump").is_none());
}
