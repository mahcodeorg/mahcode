//! The view in Rune's headless runtime, with made-up chats. No window is opened.

use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};

use mahcode_app::loader;
use mahcode_app::model::source::Source;
use mahcode_app::ui::{self, Request, State};
use rune::{App, AppSpec, Env, Runtime};
use serde_json::json;

const WIDE: (f32, f32) = (1200.0, 800.0);
const PHONE: (f32, f32) = (390.0, 760.0);

fn fixtures(name: &str) -> Source {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    std::fs::create_dir_all(&dir).unwrap();
    let bots = json!([
        {"id": "b1", "session_id": "s1", "name": "Gardener", "description": "Looks after plants",
         "icon": "avatar:201", "status": "idle"},
        {"id": "b2", "session_id": "s2", "name": "Cook", "icon": "icon:coffee",
         "color": "amber", "status": "running", "unread": true}
    ]);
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
    std::fs::write(dir.join("bots.json"), bots.to_string()).unwrap();
    std::fs::write(
        dir.join("m_s1.json"),
        serde_json::to_string(&messages).unwrap(),
    )
    .unwrap();
    Source::Fixtures(dir)
}

struct Harness {
    rt: Runtime<State>,
    requests: Receiver<Request>,
    source: Source,
    time: f64,
}

impl Harness {
    fn new(name: &str, size: (f32, f32)) -> Harness {
        let source = fixtures(name);
        let (send, requests) = mpsc::channel();
        let mut state = State::new(source.name(), send);
        state.retry();
        loader::serve_pending(&mut state, &requests, &source);
        let spec = AppSpec::without_init("test", size, ui::view);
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
            let reply = loader::fetch(&self.source, request.clone());
            self.rt.update(|state, _| state.apply(reply));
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
        [Request::Messages {
            session_id: "s1".into(),
            before: None
        }]
    );

    let viewport = h.span("chat-s1").expect("chat is shown");
    let last = h.span("m149:t").expect("the newest row is mounted");
    assert!(
        last.1 <= viewport.1 + 0.5 && last.1 > viewport.1 - 40.0,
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

    let reply = loader::fetch(&h.source, older);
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
fn a_tool_card_opens_on_click() {
    let mut h = Harness::new("tool", WIDE);
    h.open("bot-b1");
    h.serve();
    let closed = h.span("m149:t").unwrap();
    h.open("line-m149:t");
    assert!(h.rt.state.expanded.contains("m149:t"));
    let opened = h.span("m149:t").unwrap();
    assert!(
        opened.1 - opened.0 > closed.1 - closed.0 + 40.0,
        "{closed:?} {opened:?}"
    );
}

#[test]
fn the_narrow_layout_switches_between_list_and_chat() {
    let mut h = Harness::new("narrow", PHONE);
    assert!(h.rt.find("bot-b1").is_some());
    assert!(h.rt.find("draft").is_none(), "the list alone");

    h.open("bot-b1");
    h.serve();
    assert!(h.rt.find("draft").is_some());
    assert!(h.rt.find("bot-b1").is_none(), "the chat alone");

    h.open("back");
    assert!(h.rt.find("bot-b1").is_some());
    assert!(h.rt.find("draft").is_none());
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
