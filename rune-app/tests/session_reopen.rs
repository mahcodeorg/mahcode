//! A session opened before the sessions list knew it loads once the list has it, and a
//! reconnect never pulls the user out of a chat they picked while it was waiting.

use std::sync::mpsc;

use mahcode_app::model::overview::api::{Data, Want};
use mahcode_app::model::overview::types::Session;
use mahcode_app::model::overview::worker::Message as OverviewMessage;
use mahcode_app::model::servers::{Server, ServerList};
use mahcode_app::model::types::Bot;
use mahcode_app::ui::{self, Reply, Request, State};

fn bot(id: &str, session: &str) -> Bot {
    Bot {
        id: id.into(),
        session_id: session.into(),
        name: format!("Bot {id}"),
        status: "idle".into(),
        ..Bot::default()
    }
}

fn state() -> (State, mpsc::Receiver<Request>) {
    let (tx, rx) = mpsc::channel();
    let mut state = State::new("test".to_owned(), tx);
    state.online = true;
    state.apply(Reply::Bots(Ok(vec![bot("b1", "s1"), bot("b2", "s2")])));
    (state, rx)
}

fn sessions(state: &mut State, list: Vec<Session>) {
    state.apply_overview(OverviewMessage::Fetched(
        Want::Sessions,
        Ok(Data::Sessions(list)),
    ));
}

fn worker(id: &str, private: bool) -> Session {
    Session {
        id: id.into(),
        owner_session_id: Some("s1".into()),
        title: Some("Worker".into()),
        status: "idle".into(),
        private,
        ..Session::default()
    }
}

/// What a listed session asks for: its messages, its branch and its processes.
fn asked(rx: &mpsc::Receiver<Request>, id: &str) -> (bool, bool, bool) {
    let all: Vec<Request> = rx.try_iter().collect();
    let has = |f: &dyn Fn(&Request) -> bool| all.iter().any(f);
    (
        has(&|r| matches!(r, Request::Messages { session_id, .. } if session_id == id)),
        has(&|r| matches!(r, Request::Branch { session_id, .. } if session_id == id)),
        has(&|r| matches!(r, Request::Processes { session_id } if session_id == id)),
    )
}

fn with_server(state: &mut State) {
    state.servers = ServerList {
        selected: Some("a".into()),
        servers: vec![Server {
            id: "a".into(),
            name: "Server A".into(),
            base_url: "http://127.0.0.1:1".into(),
            has_token: false,
            remember_token: false,
            extra: Default::default(),
        }],
        extra: Default::default(),
    };
    state.active_server_id = Some("a".into());
}

#[test]
fn an_unlisted_session_loads_when_the_list_brings_it() {
    let (mut state, rx) = state();
    ui::automations::actions::open_session(&mut state, "ghost".into());
    state.draft = rune::TextEdit::new("half a sentence");
    let _ = rx.try_iter().count();
    sessions(&mut state, vec![worker("ghost", false)]);
    assert_eq!(
        asked(&rx, "ghost"),
        (true, true, true),
        "the chat opened early reads its messages, its branch and its processes once listed"
    );
    assert_eq!(state.draft.text, "half a sentence", "the draft stays");
}

#[test]
fn a_private_unlisted_session_stays_unread_when_listed() {
    let (mut state, rx) = state();
    ui::automations::actions::open_session(&mut state, "ghost".into());
    let _ = rx.try_iter().count();
    sessions(&mut state, vec![worker("ghost", true)]);
    assert_eq!(
        asked(&rx, "ghost"),
        (false, false, false),
        "a private chat is never asked for"
    );
}

#[test]
fn a_chat_picked_while_the_reconnect_waits_is_not_taken_away() {
    let (mut state, _rx) = state();
    with_server(&mut state);
    sessions(&mut state, vec![worker("w1", false)]);
    state.open_managed("w1");
    assert!(state.reconnect());
    state.apply(Reply::Bots(Ok(vec![bot("b1", "s1"), bot("b2", "s2")])));
    state.select("b2");
    sessions(&mut state, vec![worker("w1", false)]);
    assert!(
        state.managed_session_id().is_none(),
        "the user's own pick stands"
    );
    assert_eq!(state.selected_bot_id(), Some("b2"));
}

#[test]
fn a_reconnect_still_reopens_the_session_when_nothing_else_was_picked() {
    let (mut state, _rx) = state();
    with_server(&mut state);
    sessions(&mut state, vec![worker("w1", false)]);
    state.open_managed("w1");
    assert!(state.reconnect());
    state.apply(Reply::Bots(Ok(vec![bot("b1", "s1"), bot("b2", "s2")])));
    sessions(&mut state, vec![worker("w1", false)]);
    assert_eq!(state.managed_session_id(), Some("w1"));
}

#[test]
fn going_back_to_the_list_cancels_the_reopening() {
    let (mut state, _rx) = state();
    with_server(&mut state);
    sessions(&mut state, vec![worker("w1", false)]);
    state.open_managed("w1");
    assert!(state.reconnect());
    state.deselect();
    state.apply(Reply::Bots(Ok(vec![bot("b1", "s1"), bot("b2", "s2")])));
    sessions(&mut state, vec![worker("w1", false)]);
    assert!(
        state.managed_session_id().is_none(),
        "the user left the session; the reconnect does not bring it back"
    );
}
