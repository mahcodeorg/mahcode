//! Sending and streaming against the state, with the daemon's messages made up.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::mpsc::{self, Receiver};

use mahcode_app::model::outbox::SendState;
use mahcode_app::model::overview::api::{Data, Want};
use mahcode_app::model::overview::types::Session;
use mahcode_app::model::overview::worker::{Command as Ask, Message as Answer};
use mahcode_app::model::rows::{Delivery, RowKind};
use mahcode_app::model::sidebar::status::bot_counts_text;
use mahcode_app::model::socket::Incoming;
use mahcode_app::model::types::{Bot, Message, Page, Role};
use mahcode_app::model::wire::{self, Command, ServerMessage};
use mahcode_app::ui::{Reply, Request, State};
use serde_json::{Value, json};

struct App {
    state: State,
    requests: Receiver<Request>,
    sent: Rc<RefCell<Vec<Command>>>,
}

fn bot(status: &str) -> Bot {
    Bot {
        id: "b1".into(),
        session_id: "s1".into(),
        name: "Gardener".into(),
        status: status.into(),
        ..Bot::default()
    }
}

fn message(id: &str, role: Role, content: &str) -> Message {
    Message {
        id: id.into(),
        role,
        content: content.into(),
        created_at: "2026-03-01T10:00:00Z".into(),
        ..Message::default()
    }
}

impl App {
    fn new(status: &str) -> App {
        let (send, requests) = mpsc::channel();
        let mut state = State::new("test".into(), send);
        let sent = Rc::new(RefCell::new(Vec::new()));
        let wire = sent.clone();
        state.link = Some(Box::new(move |c| wire.borrow_mut().push(c)));
        state.apply(Reply::Bots(Ok(vec![bot(status)])));
        state.live(Incoming::Up);
        state.select("b1");
        let mut app = App {
            state,
            requests,
            sent,
        };
        app.page(vec![
            message("u0", Role::User, "Water the ferns."),
            message("a0", Role::Assistant, "Done."),
        ]);
        app.asked();
        app.commands();
        app
    }

    fn page(&mut self, messages: Vec<Message>) {
        self.state.apply(Reply::Messages {
            session_id: "s1".into(),
            before: None,
            page: Ok(Page {
                messages,
                has_more: false,
            }),
        });
    }

    fn asked(&mut self) -> Vec<Request> {
        self.requests.try_iter().collect()
    }

    fn commands(&mut self) -> Vec<Command> {
        self.sent.borrow_mut().drain(..).collect()
    }

    fn say(&mut self, text: &str) {
        self.state.draft = rune::TextEdit::new(text);
        self.state.send();
    }

    /// Feeds messages as the daemon writes them.
    fn hear(&mut self, messages: &[Value]) {
        let messages: Vec<ServerMessage> = messages
            .iter()
            .map(|m| wire::parse(&m.to_string()).expect("a known message"))
            .collect();
        self.state.live(Incoming::Messages(messages));
    }

    /// The message the last command carries, and its id.
    fn sent_id(&mut self) -> String {
        match self.commands().pop() {
            Some(Command::SendMessage { message_id, .. }) => message_id,
            Some(Command::Steer { steer_id, .. }) => steer_id,
            other => panic!("no message was sent: {other:?}"),
        }
    }

    fn rows(&self) -> &[mahcode_app::model::rows::Row] {
        &self.state.chats["s1"].rows
    }

    /// The rows' keys without the day separators, which follow the stamps.
    fn keys(&self) -> Vec<String> {
        self.rows()
            .iter()
            .filter(|r| !matches!(r.kind, RowKind::Day(_)))
            .map(|r| r.key.clone())
            .collect()
    }

    fn texts(&self) -> Vec<String> {
        self.rows()
            .iter()
            .filter_map(|r| match &r.kind {
                RowKind::User { text, .. } | RowKind::Reply { text, .. } => Some(text.clone()),
                _ => None,
            })
            .collect()
    }

    fn delivery(&self, id: &str) -> Option<Delivery> {
        self.rows().iter().find_map(|r| match &r.kind {
            RowKind::User {
                delivery: Some((at, delivery)),
                ..
            } if at == id => Some(delivery.clone()),
            _ => None,
        })
    }
}

fn event(kind: &str, fields: Value) -> Value {
    let mut out = json!({"kind": "event", "type": kind, "session_id": "s1"});
    out.as_object_mut()
        .unwrap()
        .extend(fields.as_object().unwrap().clone());
    out
}

fn accepted(id: &str) -> Value {
    json!({"kind": "message_accepted", "message_id": id})
}

#[test]
fn a_sent_message_shows_at_once_and_settles_when_accepted() {
    let mut app = App::new("idle");
    app.say("  And the cactus?  ");
    let id = app.sent_id();
    assert_eq!(app.state.draft.text, "");
    assert_eq!(
        app.texts(),
        ["Water the ferns.", "Done.", "And the cactus?"]
    );
    assert_eq!(app.delivery(&id), Some(Delivery::Sending));
    assert!(app.state.running("s1"), "Stop shows while it is on its way");

    app.hear(&[accepted(&id)]);
    assert_eq!(app.delivery(&id), None);
    assert!(app.state.outbox.items.is_empty());
    let key: Vec<_> = app.rows().iter().filter(|r| r.key == id).collect();
    assert_eq!(key.len(), 1, "the same row, not a second one");
}

#[test]
fn a_refused_message_keeps_its_text_and_retries_under_the_same_id() {
    let mut app = App::new("idle");
    app.say("Repot the basil");
    let id = app.sent_id();
    app.hear(&[json!({"kind": "error", "message": "the session is locked"})]);
    assert_eq!(
        app.delivery(&id),
        Some(Delivery::Failed("the session is locked".into()))
    );

    app.state.resend(&id);
    assert_eq!(app.sent_id(), id);
    assert_eq!(app.delivery(&id), Some(Delivery::Sending));
}

#[test]
fn a_dropped_connection_fails_the_message_and_reloads_on_return() {
    let mut app = App::new("idle");
    app.say("Repot the basil");
    let id = app.sent_id();
    app.state.live(Incoming::Down);
    assert!(matches!(app.delivery(&id), Some(Delivery::Failed(_))));
    assert!(app.state.lost);
    assert_eq!(app.texts().len(), 3, "the chat stays readable");

    app.say("Typed while offline");
    assert!(app.commands().is_empty());
    let offline = app.state.outbox.items[1].id.clone();
    assert!(matches!(app.delivery(&offline), Some(Delivery::Failed(_))));

    app.state.live(Incoming::Up);
    assert!(app.asked().contains(&Request::Bots));
    assert!(
        app.commands()
            .iter()
            .all(|c| matches!(c, Command::Watch { .. })),
        "nothing is sent again on its own"
    );
    // The first one had arrived after all: the stored chat says so.
    app.page(vec![
        message("u0", Role::User, "Water the ferns."),
        message("a0", Role::Assistant, "Done."),
        message(&id, Role::User, "Repot the basil"),
    ]);
    assert_eq!(app.delivery(&id), None);
    assert_eq!(app.state.outbox.items.len(), 1);
    app.state.resend(&offline);
    assert_eq!(app.sent_id(), offline);
}

#[test]
fn repeated_events_add_nothing() {
    let mut app = App::new("idle");
    app.say("Once");
    let id = app.sent_id();
    let added = event(
        "user_message_added",
        json!({"message_id": id, "content": "Once"}),
    );
    app.hear(&[added.clone(), accepted(&id), added.clone(), accepted(&id)]);
    app.hear(&[added]);
    assert_eq!(app.texts().iter().filter(|t| *t == "Once").count(), 1);

    let other = event(
        "user_message_added",
        json!({"message_id": "tg", "content": "Twice"}),
    );
    app.hear(&[other.clone(), other]);
    assert_eq!(app.texts().iter().filter(|t| *t == "Twice").count(), 1);
}

#[test]
fn the_stored_answer_replaces_the_streamed_one_in_place() {
    let mut app = App::new("idle");
    app.say("Count the pots");
    let id = app.sent_id();
    app.hear(&[
        accepted(&id),
        event("session_status_changed", json!({"status": "running"})),
        event(
            "thinking_delta",
            json!({"message_id": "a1", "delta": "Pots…"}),
        ),
        event(
            "token_delta",
            json!({"message_id": "a1", "delta": "There are "}),
        ),
        event(
            "token_delta",
            json!({"message_id": "a1", "delta": "seven."}),
        ),
        event(
            "tool_started",
            json!({"message_id": "a1", "call_id": "c1", "tool_name": "read",
                   "arguments": {"path": "pots.txt"}}),
        ),
    ]);
    assert_eq!(app.texts().last().unwrap(), "There are seven.");
    let running = app
        .rows()
        .iter()
        .any(|r| matches!(&r.kind, RowKind::Tool { running: true, .. }));
    assert!(running);
    let keys = app.keys();

    app.hear(&[event(
        "tool_completed",
        json!({"message_id": "a1", "call_id": "c1", "is_error": false, "output": "7"}),
    )]);
    app.asked();
    // A read in the middle of the turn lags behind what was streamed.
    app.page(vec![
        message("u0", Role::User, "Water the ferns."),
        message("a0", Role::Assistant, "Done."),
        message(&id, Role::User, "Count the pots"),
        message("a1", Role::Assistant, "There"),
    ]);
    assert_eq!(app.texts().last().unwrap(), "There are seven.");
    assert_eq!(app.keys(), keys);

    app.hear(&[
        event("session_status_changed", json!({"status": "idle"})),
        event("turn_completed", json!({"duration_ms": 900})),
    ]);
    assert!(
        app.asked()
            .iter()
            .any(|r| matches!(r, Request::Messages { .. }))
    );
    let mut stored = message("a1", Role::Assistant, "There are seven.");
    stored.thinking = Some("Pots…".into());
    stored.tool_calls = serde_json::from_value(json!([
        {"id": "c1", "tool_name": "read", "arguments": {"path": "pots.txt"}, "result": "7"}
    ]))
    .unwrap();
    app.page(vec![
        message("u0", Role::User, "Water the ferns."),
        message("a0", Role::Assistant, "Done."),
        message(&id, Role::User, "Count the pots"),
        stored,
    ]);
    assert_eq!(app.texts().last().unwrap(), "There are seven.");
    assert_eq!(app.state.chats["s1"].transcript.messages.len(), 4);
    assert!(app.rows().iter().any(|r| r.key == "a1"));
}

#[test]
fn a_retry_throws_the_partial_answer_away() {
    let mut app = App::new("running");
    app.hear(&[
        event(
            "token_delta",
            json!({"message_id": "a1", "delta": "Half an ans"}),
        ),
        event(
            "provider_retry",
            json!({"message_id": "a1", "attempt": 1, "max_retries": 3,
                   "error": "overloaded", "retry_in_seconds": 2}),
        ),
    ]);
    assert!(!app.texts().iter().any(|t| t.starts_with("Half")));
    assert!(app.state.chats["s1"].retrying.is_some());
    app.hear(&[event(
        "token_delta",
        json!({"message_id": "a1", "delta": "Whole."}),
    )]);
    assert_eq!(app.texts().last().unwrap(), "Whole.");
    assert!(app.state.chats["s1"].retrying.is_none());
}

#[test]
fn a_message_into_a_running_turn_waits_until_it_is_taken() {
    let mut app = App::new("running");
    app.say("Also the orchid");
    let id = match app.commands().pop() {
        Some(Command::Steer { steer_id, .. }) => steer_id,
        other => panic!("not a steer: {other:?}"),
    };
    app.hear(&[
        json!({"kind": "steer_accepted", "steer_id": id}),
        event(
            "waiting_messages_changed",
            json!({"messages": [{"id": id, "content": "Also the orchid",
                                 "can_force": true, "forcing": false}]}),
        ),
        event(
            "token_delta",
            json!({"message_id": "a1", "delta": "Still working."}),
        ),
    ]);
    assert_eq!(
        app.delivery(&id),
        Some(Delivery::Waiting {
            can_force: true,
            forcing: false,
            held: false
        })
    );
    assert_eq!(
        app.texts().last().unwrap(),
        "Also the orchid",
        "stays at the end"
    );
    app.state.force_send(&id);
    assert!(matches!(
        app.commands().pop(),
        Some(Command::ForceSteer { .. })
    ));

    app.hear(&[
        event(
            "waiting_messages_changed",
            json!({"messages": [], "taken": [id]}),
        ),
        event(
            "token_delta",
            json!({"message_id": "a2", "delta": "The orchid too."}),
        ),
    ]);
    assert_eq!(app.delivery(&id), None);
    let texts = app.texts();
    assert_eq!(
        &texts[texts.len() - 2..],
        ["Also the orchid", "The orchid too."]
    );
}

#[test]
fn a_rejected_steer_goes_out_once_the_bot_is_idle() {
    let mut app = App::new("running");
    app.say("Also the orchid");
    let id = app.sent_id();
    app.hear(&[json!({"kind": "steer_rejected", "steer_id": id, "reason": "no turn"})]);
    assert_eq!(app.delivery(&id), Some(Delivery::Queued));
    assert!(app.commands().is_empty());
    app.hear(&[event("session_status_changed", json!({"status": "idle"}))]);
    match app.commands().pop() {
        Some(Command::SendMessage { message_id, .. }) => assert_eq!(message_id, id),
        other => panic!("not sent: {other:?}"),
    }
    assert_eq!(app.state.outbox.items[0].state, SendState::Sending);
}

#[test]
fn stop_cancels_and_a_question_is_shown() {
    let mut app = App::new("running");
    app.state.stop();
    assert_eq!(
        app.commands(),
        [Command::Cancel {
            session_id: "s1".into()
        }]
    );
    assert!(app.state.chats["s1"].stopping);
    app.hear(&[
        event("session_status_changed", json!({"status": "idle"})),
        event(
            "question_requested",
            json!({"message_id": "a1", "call_id": "q", "question": "Which pot?",
                   "options": [{"label": "Blue"}], "multi": false}),
        ),
    ]);
    let chat = &app.state.chats["s1"];
    assert!(!chat.stopping && chat.question.is_some());
}

#[test]
fn only_a_focused_window_marks_the_chat_read() {
    let mut app = App::new("idle");
    app.state.marks_read = true;
    let finished = event("turn_completed", json!({"duration_ms": 1}));
    app.hear(std::slice::from_ref(&finished));
    let read = |r: &Request| matches!(r, Request::MarkRead { .. });
    assert!(!app.asked().iter().any(read), "nobody is looking");
    app.state.set_focused(true);
    app.hear(&[finished]);
    assert!(app.asked().iter().any(read));

    app.state.marks_read = false;
    app.hear(&[event("turn_completed", json!({"duration_ms": 1}))]);
    assert!(!app.asked().iter().any(read), "headless never marks");
}

#[test]
fn a_draft_is_kept_per_chat() {
    let mut app = App::new("idle");
    let mut other = bot("idle");
    (other.id, other.session_id) = ("b2".into(), "s2".into());
    app.state.apply(Reply::Bots(Ok(vec![bot("idle"), other])));
    app.state.draft = rune::TextEdit::new("half a thought");
    app.state.select("b2");
    assert_eq!(app.state.draft.text, "");
    app.state.draft = rune::TextEdit::new("another");
    app.state.select("b1");
    assert_eq!(app.state.draft.text, "half a thought");
}

#[test]
fn managed_session_is_a_full_chat_with_own_draft_and_queue() {
    let mut app = App::new("idle");
    let (ask, asked) = mpsc::channel();
    app.state.overview.connect(ask);
    let session = Session {
        id: "m1".into(),
        owner_session_id: Some("s1".into()),
        status: "running".into(),
        ..Session::default()
    };
    app.state.apply_overview(Answer::Fetched(
        Want::Sessions,
        Ok(Data::Sessions(vec![session])),
    ));
    app.state.draft = rune::TextEdit::new("For the bot only.");
    app.state.open_managed("m1");
    assert_eq!(
        app.commands(),
        [Command::Watch {
            session_ids: vec!["s1".into(), "m1".into()]
        }]
    );
    assert_eq!(app.state.draft.text, "");
    app.state.apply(Reply::Messages {
        session_id: "m1".into(),
        before: None,
        page: Ok(Page {
            messages: vec![message("mu", Role::User, "Prune the roses.")],
            has_more: false,
        }),
    });

    app.hear(&[
        event(
            "token_delta",
            json!({"session_id": "m1", "message_id": "ma", "delta": "Pruning."}),
        ),
        event(
            "waiting_messages_changed",
            json!({"session_id": "m1", "taken": [],
                   "messages": [{"id": "w1", "content": "Also the hedge.", "can_force": true}]}),
        ),
    ]);
    assert_eq!(app.state.chats["m1"].transcript.messages.len(), 2);
    assert_eq!(app.state.chats["s1"].transcript.messages.len(), 2);
    assert_eq!(app.state.chats["m1"].waiting.len(), 1);

    app.state.take_back("w1");
    assert_eq!(app.state.draft.text, "Also the hedge.");
    app.state.send();
    assert_eq!(app.state.outbox.items.len(), 1);
    assert_eq!(app.state.outbox.items[0].session_id, "m1");
    assert!(app.state.outbox.items[0].steer);

    app.state.stop();
    let cmds = app.commands();
    assert!(
        cmds.iter()
            .any(|c| matches!(c, Command::RemoveWaiting { session_id, .. } if session_id == "m1"))
    );
    assert!(
        cmds.iter()
            .any(|c| matches!(c, Command::Cancel { session_id } if session_id == "m1"))
    );

    asked.try_iter().for_each(drop);
    app.hear(&[event(
        "session_status_changed",
        json!({"session_id": "m1", "status": "idle"}),
    )]);
    assert!(
        asked
            .try_iter()
            .any(|c| matches!(c, Ask::Fetch(Want::Sessions))),
        "the panel hears of it at once"
    );

    app.state.close_managed();
    assert_eq!(app.state.draft.text, "For the bot only.");
    assert_eq!(
        app.commands(),
        [Command::Watch {
            session_ids: vec!["s1".into()]
        }]
    );
    app.state.send();
    assert!(
        matches!(app.commands().pop(), Some(Command::SendMessage { session_id, .. }) if session_id == "s1")
    );
}

#[test]
fn a_new_schedule_moves_the_counter_without_a_click() {
    let mut app = App::new("idle");
    app.state.bots[0].details.schedule_count = 1;
    let (ask, asked) = mpsc::channel();
    app.state.overview.connect(ask);
    app.state.overview_shown("b1");
    asked.try_iter().for_each(drop);
    app.asked();
    let count = |app: &App| bot_counts_text(0, app.state.bots[0].details.schedule_count);
    assert_eq!(count(&app), "1 schedule");

    app.hear(&[
        event("automation_updated", json!({})),
        event("automation_run", json!({})),
    ]);
    let reads: Vec<Want> = asked
        .try_iter()
        .filter_map(|c| match c {
            Ask::Fetch(w) => Some(w),
            _ => None,
        })
        .collect();
    assert_eq!(reads, [Want::Schedules("b1".into())], "one read per batch");
    assert_eq!(app.asked(), [Request::Bots]);
    assert_eq!(count(&app), "1 schedule", "until the bots list is read");

    let mut added = bot("idle");
    added.details.schedule_count = 2;
    app.state.apply(Reply::Bots(Ok(vec![added])));
    assert_eq!(count(&app), "2 schedules");

    app.asked();
    app.hear(&[event("automation_updated", json!({}))]);
    let reads: Vec<Want> = asked
        .try_iter()
        .filter_map(|c| match c {
            Ask::Fetch(w) => Some(w),
            _ => None,
        })
        .collect();
    assert_eq!(reads, [Want::Schedules("b1".into())]);
    assert_eq!(app.asked(), [Request::Bots]);
    let mut removed = bot("idle");
    removed.details.schedule_count = 1;
    app.state.apply(Reply::Bots(Ok(vec![removed])));
    assert_eq!(count(&app), "1 schedule");
}

#[test]
fn a_schedule_event_without_an_overview_reads_only_the_bots_list() {
    let mut app = App::new("idle");
    let (ask, asked) = mpsc::channel();
    app.state.overview.connect(ask);
    app.asked();
    app.hear(&[json!({"kind": "event", "type": "automation_updated"})]);
    assert_eq!(
        app.asked(),
        [Request::Bots],
        "the sidebar's count stays right"
    );
    assert_eq!(asked.try_iter().count(), 0, "no overview, no schedule read");
}

#[test]
fn a_mailbox_change_is_read_for_the_watched_bot_with_a_mailbox_row() {
    let mut app = App::new("idle");
    let (ask, asked) = mpsc::channel();
    app.state.overview.connect(ask);
    app.state.overview_shown("b1");
    asked.try_iter().for_each(drop);
    app.hear(&[json!({"kind": "event", "type": "mailbox_changed"})]);
    let reads: Vec<Want> = asked
        .try_iter()
        .filter_map(|c| match c {
            Ask::Fetch(w) => Some(w),
            _ => None,
        })
        .collect();
    assert_eq!(reads, [Want::Mailbox("b1".into())]);

    let mut personal = bot("idle");
    (personal.id, personal.session_id, personal.kind) =
        ("b2".into(), "s2".into(), "personal".into());
    app.state.apply(Reply::Bots(Ok(vec![personal])));
    app.state.overview_shown("b2");
    asked.try_iter().for_each(drop);
    app.hear(&[json!({"kind": "event", "type": "mailbox_changed"})]);
    assert_eq!(asked.try_iter().count(), 0, "a personal bot has no mailbox");
}

#[test]
fn the_open_overview_is_read_again_after_the_connection_returns() {
    let mut app = App::new("idle");
    let (ask, asked) = mpsc::channel();
    app.state.overview.connect(ask);
    app.state.overview_shown("b1");
    asked.try_iter().for_each(drop);
    app.asked();
    app.state.live(Incoming::Down);
    app.state.live(Incoming::Up);
    let reads: Vec<Want> = asked
        .try_iter()
        .filter_map(|c| match c {
            Ask::Fetch(w) => Some(w),
            _ => None,
        })
        .collect();
    assert_eq!(
        reads
            .iter()
            .filter(|w| **w == Want::Schedules("b1".into()))
            .count(),
        1
    );
    assert_eq!(
        reads
            .iter()
            .filter(|w| **w == Want::Mailbox("b1".into()))
            .count(),
        1
    );
}
