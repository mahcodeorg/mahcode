//! Messages sent while a compaction runs: kept, answered once, in order.

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use mahcode_core::{Message, MessageId, Role, SessionId, SystemEvent};
use tokio::sync::Semaphore;
use tokio::sync::broadcast::Receiver;
use tokio::task::JoinHandle;

use super::*;
use crate::bot_compactor::{compact_bot_session, is_compacting};
use crate::bot_context_test_support::{Fixture, Kind, fixture};
use crate::db_bots::BotRecord;

/// A bot with enough history to compact, and its compaction held at the gate.
struct Compacting {
    fx: Fixture,
    bot: BotRecord,
    gate: Arc<Semaphore>,
    run: JoinHandle<Result<(), String>>,
}

fn history(fx: &Fixture, session_id: SessionId) {
    for turn in 0..4 {
        fx.state.db.insert_message(&Message::user(session_id, format!("question {turn}"))).unwrap();
        fx.state.db.insert_message(&Message::assistant(session_id, format!("answer {turn}"))).unwrap();
    }
}

async fn until(what: &str, done: impl Fn() -> bool) {
    for _ in 0..1000 {
        if done() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    panic!("timed out: {what}");
}

async fn compacting(id: &str) -> Compacting {
    let fx = fixture();
    let bot = fx.bot(id, false);
    history(&fx, bot.session_id);
    let gate = Arc::new(Semaphore::new(0));
    *fx.model.summary_gate.lock().unwrap() = Some(gate.clone());
    let state = fx.state.clone();
    let bot_id = bot.id.clone();
    let run = tokio::spawn(async move {
        compact_bot_session(&state, &bot_id).await.map(|_| ()).map_err(|e| e.to_string())
    });
    until("summary requested", || requests(&fx, Kind::Summary).len() == 1).await;
    Compacting { fx, bot, gate, run }
}

fn requests(fx: &Fixture, kind: Kind) -> Vec<Vec<Message>> {
    let all = fx.model.requests.lock().unwrap();
    all.iter().filter(|(k, _)| *k == kind).map(|(_, m)| m.clone()).collect()
}

/// Send like the websocket does: hold first, then run in the background.
fn send(fx: &Fixture, session_id: SessionId, text: &str) -> (MessageId, JoinHandle<()>) {
    let id = MessageId::new();
    (id, send_as(fx, session_id, id, text))
}

fn send_as(fx: &Fixture, session_id: SessionId, id: MessageId, text: &str) -> JoinHandle<()> {
    let messages = vec![(text.to_string(), Some(id))];
    let mut ticket = crate::turn_queue::QueuedTurn::enter(&fx.state.db, session_id);
    ticket.hold(&fx.state, &messages, None, None, None);
    let state = fx.state.clone();
    tokio::spawn(async move {
        crate::turn_queue::dispatch_turn_queued(state, session_id, messages, None, None, None, ticket).await;
    })
}

fn waiting(fx: &Fixture, session_id: SessionId) -> Vec<String> {
    waiting_list(&fx.state, session_id).into_iter().map(|m| m.content).collect()
}

fn transcript(fx: &Fixture, session_id: SessionId) -> Vec<(Role, String)> {
    fx.state.db.list_messages(&session_id).unwrap().into_iter().map(|m| (m.role, m.content)).collect()
}

fn position(rows: &[(Role, String)], text: &str) -> usize {
    let found: Vec<usize> = rows.iter().enumerate().filter(|(_, m)| m.1 == text).map(|(i, _)| i).collect();
    assert_eq!(found.len(), 1, "{text:?} once in {rows:?}");
    found[0]
}

fn divider(rows: &[(Role, String)]) -> usize {
    rows.iter().position(|m| m.1.starts_with("[mahcode:bot-checkpoint]")).expect("divider")
}

fn errors(events: &mut Receiver<SystemEvent>) -> Vec<String> {
    let mut found = Vec::new();
    while let Ok(event) = events.try_recv() {
        if let SystemEvent::ErrorOccurred { message, .. } = event {
            found.push(message);
        }
    }
    found
}

#[tokio::test]
async fn a_message_waits_and_is_answered_after_the_summary() {
    let c = compacting("held-one").await;
    let sid = c.bot.session_id;
    let (ack_tx, mut acks) = crate::ws_outbox::channel(crate::ws_outbox::MAX_QUEUED_BYTES);
    let id = MessageId::new();
    let messages = vec![("while compacting".to_string(), Some(id))];
    let mut ticket = crate::turn_queue::QueuedTurn::enter(&c.fx.state.db, sid);
    ticket.hold(&c.fx.state, &messages, None, Some(&ack_tx), None);
    let state = c.fx.state.clone();
    let turn = tokio::spawn(crate::turn_queue::dispatch_turn_queued(state, sid, messages, None, Some(ack_tx), None, ticket));

    // Acknowledged and listed at once, but not yet part of the transcript.
    assert!(acks.try_recv().unwrap().contains(&id.to_string()));
    let listed = waiting_list(&c.fx.state, sid);
    assert_eq!(listed.len(), 1);
    assert!(listed[0].after_compaction && !listed[0].can_force);
    assert!(!transcript(&c.fx, sid).iter().any(|m| m.1 == "while compacting"));
    assert!(requests(&c.fx, Kind::Turn).is_empty());

    c.gate.add_permits(1);
    c.run.await.unwrap().unwrap();
    turn.await.unwrap();

    let summary = requests(&c.fx, Kind::Summary);
    assert!(summary[0].iter().all(|m| !m.content.contains("while compacting")));
    let turns = requests(&c.fx, Kind::Turn);
    assert_eq!(turns.len(), 1);
    let sent = &turns[0];
    let summarized = sent.iter().position(|m| m.content.contains("<compacted-history>")).unwrap();
    let asked: Vec<usize> = (0..sent.len()).filter(|&i| sent[i].content.contains("while compacting")).collect();
    assert_eq!(asked.len(), 1);
    assert!(asked[0] > summarized);

    let rows = transcript(&c.fx, sid);
    assert!(position(&rows, "while compacting") > divider(&rows));
    assert!(position(&rows, "Understood.") > position(&rows, "while compacting"));
    assert!(waiting(&c.fx, sid).is_empty());
    assert!(acks.try_recv().is_err(), "acknowledged once");
}

#[tokio::test]
async fn several_messages_run_in_order_without_another_compaction() {
    let c = compacting("held-several").await;
    let sid = c.bot.session_id;
    let listener = crate::bot_compactor::spawn_bot_auto_compact(c.fx.state.clone());
    let (first_id, first) = send(&c.fx, sid, "first");
    let (_, second) = send(&c.fx, sid, "second");
    // A client resending after a reconnect changes nothing.
    let again = send_as(&c.fx, sid, first_id, "first");
    assert_eq!(waiting(&c.fx, sid), ["first", "second"]);

    c.gate.add_permits(4);
    c.run.await.unwrap().unwrap();
    for turn in [first, second, again] {
        turn.await.unwrap();
    }

    let rows = transcript(&c.fx, sid);
    assert!(position(&rows, "first") < position(&rows, "second"));
    assert_eq!(requests(&c.fx, Kind::Turn).len(), 2);
    assert!(!requests(&c.fx, Kind::Turn)[0].iter().any(|m| m.content == "second"));
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(requests(&c.fx, Kind::Summary).len(), 1);
    listener.abort();
}

#[tokio::test]
async fn a_failed_compaction_still_answers() {
    let c = compacting("held-failed").await;
    let sid = c.bot.session_id;
    c.fx.model.fail_summary.store(true, Ordering::SeqCst);
    let (_, turn) = send(&c.fx, sid, "still there?");
    c.gate.add_permits(1);
    c.run.await.unwrap().unwrap_err();
    turn.await.unwrap();
    assert_eq!(requests(&c.fx, Kind::Turn).len(), 1);
    position(&transcript(&c.fx, sid), "Understood.");
    assert!(waiting(&c.fx, sid).is_empty());
}

#[tokio::test]
async fn the_stop_button_cancels_the_compaction_and_answers() {
    let c = compacting("held-stop-button").await;
    let sid = c.bot.session_id;
    let mut events = c.fx.state.event_bus.subscribe();
    let (_, turn) = send(&c.fx, sid, "after stop");
    let pending = crate::session_stop::begin_user_stop(&c.fx.state, sid).unwrap();
    assert_eq!(waiting(&c.fx, sid), ["after stop"]);
    crate::session_stop::finish_stop(&c.fx.state, pending).await;
    c.run.await.unwrap().unwrap_err();
    turn.await.unwrap();
    assert!(!is_compacting(&sid));
    assert_eq!(requests(&c.fx, Kind::Turn).len(), 1);
    position(&transcript(&c.fx, sid), "Understood.");
    assert_eq!(errors(&mut events), Vec::<String>::new());
}

#[tokio::test]
async fn a_full_stop_keeps_the_message_and_says_it_was_not_answered() {
    let c = compacting("held-full-stop").await;
    let sid = c.bot.session_id;
    let mut events = c.fx.state.event_bus.subscribe();
    let (_, turn) = send(&c.fx, sid, "never answered");
    crate::session_stop::stop_session(&c.fx.state, sid).await.unwrap();
    c.run.await.unwrap().unwrap_err();
    turn.await.unwrap();
    position(&transcript(&c.fx, sid), "never answered");
    assert!(requests(&c.fx, Kind::Turn).is_empty());
    assert!(waiting(&c.fx, sid).is_empty());
    assert!(errors(&mut events).iter().any(|e| e.contains("1 waiting message(s) not answered")));
}

#[tokio::test]
async fn a_removed_message_is_never_sent() {
    let c = compacting("held-removed").await;
    let sid = c.bot.session_id;
    let (id, removed) = send(&c.fx, sid, "take it back");
    let (_, kept) = send(&c.fx, sid, "keep me");
    remove(&c.fx.state, sid, id);
    assert_eq!(waiting(&c.fx, sid), ["keep me"]);
    c.gate.add_permits(1);
    c.run.await.unwrap().unwrap();
    removed.await.unwrap();
    kept.await.unwrap();
    assert!(!transcript(&c.fx, sid).iter().any(|m| m.1 == "take it back"));
    assert_eq!(requests(&c.fx, Kind::Turn).len(), 1);
}

#[tokio::test]
async fn a_steer_during_compaction_is_held() {
    let c = compacting("held-steer").await;
    let sid = c.bot.session_id;
    let id = MessageId::new();
    assert!(hold_steer(&c.fx.state, sid, id, "steered"));
    assert_eq!(waiting(&c.fx, sid), ["steered"]);
    c.gate.add_permits(1);
    c.run.await.unwrap().unwrap();
    until("answered", || requests(&c.fx, Kind::Turn).len() == 1).await;
    until("delivered", || waiting(&c.fx, sid).is_empty()).await;
    assert!(!hold_steer(&c.fx.state, sid, MessageId::new(), "normal"));
}

/// What a CLI engine is seeded with never repeats a message that still waits.
#[tokio::test]
async fn the_external_seed_leaves_a_waiting_message_to_its_own_turn() {
    let c = compacting("held-external").await;
    let sid = c.bot.session_id;
    let (_, turn) = send(&c.fx, sid, "for the engine");
    turn.abort();
    c.gate.add_permits(1);
    c.run.await.unwrap().unwrap();
    let (_, seed) = crate::bot_compactor::build_external_checkpoint_seed(&c.fx.state, sid, "for the engine").unwrap();
    assert!(!seed.contains("for the engine"), "{seed}");
    assert_eq!(waiting(&c.fx, sid), ["for the engine"]);
}

/// After a restart the rows are all that is left of the waiting messages.
#[tokio::test]
async fn waiting_messages_are_answered_after_a_restart() {
    let fx = fixture();
    let bot = fx.bot("held-restart", false);
    let sid = bot.session_id;
    history(&fx, sid);
    let origin = fx.bot("held-restart-origin", false).session_id;
    for (text, origin) in [("before restart", None), ("from an agent", Some(origin))] {
        let id = MessageId::new();
        let held = HeldMessage {
            id,
            group: id,
            content: text.into(),
            model: None,
            origin,
            via: None,
            hold_reason: "compaction".into(),
            resume_at: None,
        };
        fx.state.db.hold_message(sid, &held).unwrap();
    }

    resume(&fx.state);
    until("both answered", || {
        transcript(&fx, sid).iter().filter(|m| m.1 == "Understood.").count() == 2
    })
    .await;

    let rows = transcript(&fx, sid);
    assert!(position(&rows, "before restart") < position(&rows, "from an agent"));
    assert!(waiting(&fx, sid).is_empty());
    let from = fx.state.db.list_message_origins_for_session(sid).unwrap();
    assert_eq!(from.values().copied().collect::<Vec<_>>(), [origin]);
}

#[tokio::test]
async fn hold_steer_returns_false_when_quota_hold_does_not_persist() {
    let fx = fixture();
    let bot = fx.bot("held-steer-race", false);
    let sid = bot.session_id;
    let qb = crate::quota_block::QuotaBlockInfo {
        provider: "antigravity".into(),
        provider_label: "Antigravity".into(),
        group_label: None,
        window_label: Some("5h".into()),
        resets_at: None,
        resume_at: None,
        raw_message: "quota exceeded".into(),
        hit_at: chrono::Utc::now().to_rfc3339(),
        auto_resume_scheduled: false,
        auto_resume_at: None,
    };
    fx.state.db.set_session_quota_blocked(&sid, Some(&qb)).unwrap();

    // Persist a message with the same ID before hold_steer runs so `keep_with_reason`
    // refuses to insert into `held_messages` (simulating `ticket.hold` returning None).
    let already_known = MessageId::new();
    let mut existing = Message::user(sid, "already delivered");
    existing.id = already_known;
    fx.state.db.insert_message(&existing).unwrap();

    assert!(
        !hold_steer(&fx.state, sid, already_known, "already delivered"),
        "hold_steer must return false when the message was not actually held"
    );
    assert!(waiting(&fx, sid).is_empty());

    // A brand-new steer during the quota block IS actually held and returns true.
    let fresh_id = MessageId::new();
    assert!(hold_steer(&fx.state, sid, fresh_id, "queued behind quota"));
    assert_eq!(waiting(&fx, sid), ["queued behind quota"]);
}
