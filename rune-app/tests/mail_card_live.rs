//! A bot's mail that reaches the chat live is a mail card from its first frame, whichever of the
//! daemon's two events comes first.

use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};

use mahcode_app::loader;
use mahcode_app::model::rows::RowKind;
use mahcode_app::model::socket::Incoming;
use mahcode_app::model::source::Source;
use mahcode_app::model::wire::{Event, ServerMessage, WaitingMessage};
use mahcode_app::ui::transcript::entrance;
use mahcode_app::ui::{self, Request, State};
use rune::{App, AppSpec, Env, Runtime};
use serde_json::json;

const SIZE: (f32, f32) = (1280.0, 820.0);
const MAIL: &str = "[From another bot: Nova]\n> The seedlings need water.";

struct Harness {
    rt: Runtime<State>,
    _requests: Receiver<Request>,
}

impl Harness {
    fn new(name: &str) -> Self {
        let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let bots = json!([{"id": "b1", "session_id": "s1", "name": "Gardener"}]);
        std::fs::write(dir.join("bots.json"), bots.to_string()).unwrap();
        let history = json!([{"id": "m0", "role": "assistant", "content": "Ready.",
                              "created_at": "2026-03-01T10:00:00Z"}]);
        std::fs::write(dir.join("m_s1.json"), history.to_string()).unwrap();
        let source = Source::Fixtures(dir);
        let (send, requests) = mpsc::channel();
        let mut state = State::new(source.name(), send);
        state.link = Some(Box::new(|_| {}));
        state.online = true;
        state.retry();
        loader::serve_pending(&mut state, &requests, &source);
        let mut spec = AppSpec::without_init("mail_card_live", SIZE, ui::view);
        spec.poll = Some(ui::poll);
        let mut rt = App::new(spec)
            .init(move || state)
            .headless_runtime(SIZE, Env::new(true, 1.0));
        rt.frame(0.0);
        rt.update(|s, _| s.select("b1"));
        rt.update(|s, _| loader::serve_pending(s, &requests, &source));
        let mut h = Self {
            rt,
            _requests: requests,
        };
        h.wait(1.0);
        h
    }

    fn wait(&mut self, secs: f64) {
        for _ in 0..(secs * 60.0).round() as usize {
            self.rt.frame(1.0 / 60.0);
        }
    }

    fn live(&mut self, event: Event) {
        self.rt
            .update(move |s, _| s.live(Incoming::Messages(vec![ServerMessage::Event(event)])));
        self.rt.frame(0.0);
    }

    fn is_card(&self) -> bool {
        let chat = &self.rt.state.chats["s1"];
        let row = chat.rows.iter().find(|r| r.key == "w1").expect("the row");
        match &row.kind {
            RowKind::Mail { peer, .. } => {
                assert_eq!(peer.name, "Nova");
                true
            }
            RowKind::User { .. } => false,
            other => panic!("unexpected row {other:?}"),
        }
    }
}

fn entry(origin: bool) -> WaitingMessage {
    WaitingMessage {
        id: "w1".into(),
        content: MAIL.into(),
        origin_session_id: origin.then(|| "s2".into()),
        origin_title: origin.then(|| "Nova".into()),
        via: origin.then(|| "mailbox".into()),
        ..WaitingMessage::default()
    }
}

fn waiting(messages: Vec<WaitingMessage>, taken: Vec<String>) -> Event {
    Event::WaitingMessagesChanged {
        session_id: "s1".into(),
        messages,
        taken,
    }
}

fn added(origin: bool) -> Event {
    Event::UserMessageAdded {
        session_id: "s1".into(),
        message_id: "w1".into(),
        content: MAIL.into(),
        origin_session_id: origin.then(|| "s2".into()),
        origin_title: origin.then(|| "Nova".into()),
        via: origin.then(|| "mailbox".into()),
    }
}

fn take(h: &mut Harness, origin: bool) {
    h.live(waiting(vec![entry(origin)], vec![]));
    h.live(waiting(vec![], vec!["w1".into()]));
}

#[test]
fn a_taken_waiting_entry_with_an_origin_is_a_card_from_its_first_frame() {
    let mut h = Harness::new("mail_first_frame");
    take(&mut h, true);
    assert!(h.is_card());
    h.live(added(true));
    assert!(h.is_card());
}

#[test]
fn the_stored_message_gives_a_plain_entry_its_origin() {
    let mut h = Harness::new("mail_merge");
    take(&mut h, false);
    assert!(!h.is_card());
    let at = h.rt.state.chats["s1"].transcript.messages[1]
        .created_at
        .clone();
    h.live(added(true));
    assert!(h.is_card());
    let messages = &h.rt.state.chats["s1"].transcript.messages;
    assert_eq!(messages.len(), 2);
    assert_eq!(messages[1].created_at, at);
    assert_eq!(messages[1].content, MAIL);
    assert!(h.rt.presented(&entrance::wrapper_key("w1")).is_none());
}

#[test]
fn an_event_without_an_origin_does_not_take_it_away() {
    let mut h = Harness::new("mail_keep");
    h.live(added(true));
    h.live(added(false));
    assert!(h.is_card());
    take(&mut h, false);
    assert!(h.is_card());
}

#[test]
fn the_merge_does_not_restart_the_entrance() {
    let mut h = Harness::new("mail_entrance");
    h.live(added(false));
    h.wait(0.15);
    let wrapper = entrance::wrapper_key("w1");
    let (_, before) = h.rt.presented(&wrapper).expect("entering");
    assert!(before > 0.9, "faded in: {before}");
    h.live(added(true));
    assert!(h.is_card());
    let (_, after) = h.rt.presented(&wrapper).expect("still entering");
    assert!(after >= before, "fades in again: {after}");
    h.wait(0.5);
    assert!(h.rt.presented(&wrapper).is_none());
}

#[test]
fn an_ordinary_message_stays_an_ordinary_bubble() {
    let mut h = Harness::new("mail_ordinary");
    take(&mut h, false);
    h.live(added(false));
    assert!(!h.is_card());
}
