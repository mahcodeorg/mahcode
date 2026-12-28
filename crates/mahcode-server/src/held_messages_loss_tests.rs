//! No accepted message is lost: every way a message can fail to run ends with
//! its text in the transcript (or kept until the next start).

use std::sync::Arc;
use std::time::Duration;

use mahcode_core::{Message, MessageId, Role, Session, SessionId};
use tokio::sync::Semaphore;

use super::*;
use crate::bot_context_test_support::{Fixture, Kind, fixture};
use crate::db_bots::BotRecord;
use crate::turn_queue::{QueuedTurn, dispatch_turn_queued};

async fn until(what: &str, done: impl Fn() -> bool) {
    for _ in 0..1000 {
        if done() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    panic!("timed out: {what}");
}

fn bot(fx: &Fixture, id: &str) -> BotRecord {
    let bot = fx.bot(id, false);
    for turn in 0..4 {
        fx.turn(&bot, &format!("question {turn}"), &format!("answer {turn}"));
    }
    bot
}

fn count(fx: &Fixture, session_id: SessionId, text: &str) -> usize {
    let rows = fx.state.db.list_messages(&session_id).unwrap();
    rows.iter().filter(|m| m.role == Role::User && m.content == text).count()
}

fn turns(fx: &Fixture) -> usize {
    fx.calls(Kind::Turn).len()
}

fn queued(fx: &Fixture, session_id: SessionId, id: MessageId, text: &str) -> tokio::task::JoinHandle<bool> {
    let ticket = QueuedTurn::enter(&fx.state.db, session_id);
    let messages = vec![(text.to_string(), Some(id))];
    let state = fx.state.clone();
    tokio::spawn(dispatch_turn_queued(state, session_id, messages, None, None, None, ticket))
}

/// A hidden copy, as a message waiting for the turn lock has.
async fn copied(fx: &Fixture, session_id: SessionId, id: MessageId) {
    until("copy stored", || fx.state.db.waiting_copy(session_id, id).unwrap().is_some()).await;
}

fn hold(fx: &Fixture, session_id: SessionId, text: &str, reason: &str, via: Option<&str>) -> MessageId {
    let id = MessageId::new();
    let held = HeldMessage {
        id,
        group: id,
        content: text.into(),
        model: None,
        origin: None,
        via: via.map(str::to_string),
        hold_reason: reason.into(),
        resume_at: None,
    };
    fx.state.db.hold_message(session_id, &held).unwrap();
    id
}

fn fail_writes_of(fx: &Fixture, text: &str) {
    let sql = format!(
        "CREATE TRIGGER fail_write BEFORE INSERT ON messages WHEN NEW.content = '{text}' \
         BEGIN SELECT RAISE(ABORT, 'disk full'); END"
    );
    fx.state.db.lock().execute_batch(&sql).unwrap();
}

fn allow_writes(fx: &Fixture) {
    fx.state.db.lock().execute_batch("DROP TRIGGER fail_write").unwrap();
}

#[tokio::test]
async fn a_queued_message_survives_a_restart_without_being_run() {
    let fx = fixture();
    let sid = bot(&fx, "queued-restart").session_id;
    let lock = fx.state.db.turn_lock(sid);
    let _guard = lock.lock().await;
    let id = MessageId::new();
    let origin = fx.bot("queued-restart-origin", false).session_id;
    crate::message_origin::register_pending_origin(id, origin);
    let turn = queued(&fx, sid, id, "waiting for the lock");
    copied(&fx, sid, id).await;
    assert!(waiting_list(&fx.state, sid).is_empty(), "the copy is not listed");
    // The daemon dies: the task and its memory are gone.
    turn.abort();

    resume(&fx.state);
    resume(&fx.state);
    assert_eq!(count(&fx, sid, "waiting for the lock"), 1);
    assert_eq!(fx.state.db.get_message_origin(id).unwrap(), Some(origin));
    assert!(fx.state.db.waiting_copy(sid, id).unwrap().is_none());
    assert_eq!(turns(&fx), 0);
}

#[tokio::test]
async fn the_copy_goes_once_the_message_runs() {
    let fx = fixture();
    let sid = bot(&fx, "queued-run").session_id;
    let lock = fx.state.db.turn_lock(sid);
    let guard = lock.lock().await;
    let id = MessageId::new();
    let turn = queued(&fx, sid, id, "run me");
    copied(&fx, sid, id).await;
    drop(guard);
    assert!(!turn.await.unwrap());
    assert!(fx.state.db.waiting_copy(sid, id).unwrap().is_none());
    assert_eq!((count(&fx, sid, "run me"), turns(&fx)), (1, 1));
}

#[tokio::test]
async fn a_stopped_queued_message_is_stored_once_with_its_origin() {
    let fx = fixture();
    let sid = bot(&fx, "queued-stop").session_id;
    let origin = fx.bot("queued-stop-origin", false).session_id;
    let lock = fx.state.db.turn_lock(sid);
    let guard = lock.lock().await;
    let id = MessageId::new();
    crate::message_origin::register_pending_origin(id, origin);
    crate::message_origin::register_pending_via(id, "automation");
    let turn = queued(&fx, sid, id, "stopped");
    let again = queued(&fx, sid, id, "stopped");
    copied(&fx, sid, id).await;
    crate::session_stop::stop_session(&fx.state, sid).await.unwrap();
    drop(guard);
    turn.await.unwrap();
    again.await.unwrap();
    assert_eq!(count(&fx, sid, "stopped"), 1);
    assert_eq!(fx.state.db.get_message_origin(id).unwrap(), Some(origin));
    assert_eq!(fx.state.db.get_message_via(id).unwrap().as_deref(), Some("automation"));
    assert!(was_unanswered(id));
    assert!(fx.state.db.has_stop_latch(&sid).unwrap());
    assert_eq!(turns(&fx), 0);
}

#[tokio::test]
async fn a_turn_refused_before_writing_its_input_still_stores_it() {
    let fx = fixture();
    let sid = bot(&fx, "refused").session_id;
    let mut reply = Message::assistant(sid, "which one?");
    reply.id = MessageId::new();
    fx.state.db.insert_message(&reply).unwrap();
    fx.state
        .db
        .lock()
        .execute(
            "INSERT INTO tool_calls (id, session_id, message_id, tool_name, arguments, is_error, created_at)
             VALUES (?1, ?2, ?3, 'question', '{}', 0, 0)",
            rusqlite::params![format!("{}:q", reply.id), sid.0, reply.id.0],
        )
        .unwrap();

    assert!(queued(&fx, sid, MessageId::new(), "not an answer").await.unwrap());
    assert_eq!(count(&fx, sid, "not an answer"), 1);
    assert_eq!(turns(&fx), 0);
}

#[tokio::test]
async fn a_failed_write_is_kept_for_the_next_start() {
    let fx = fixture();
    let sid = bot(&fx, "write-fails").session_id;
    fail_writes_of(&fx, "precious");
    let id = MessageId::new();
    let (ack_tx, mut acks) = crate::ws_outbox::channel(crate::ws_outbox::MAX_QUEUED_BYTES);
    let ticket = QueuedTurn::enter(&fx.state.db, sid);
    let messages = vec![("precious".to_string(), Some(id))];
    let state = fx.state.clone();
    assert!(dispatch_turn_queued(state, sid, messages, None, Some(ack_tx), None, ticket).await);
    assert!(acks.try_recv().is_err(), "the sender keeps its copy too");
    assert_eq!(count(&fx, sid, "precious"), 0);

    allow_writes(&fx);
    resume(&fx.state);
    assert_eq!(count(&fx, sid, "precious"), 1);
}

#[tokio::test]
async fn a_held_message_that_cannot_be_written_does_not_loop() {
    let fx = fixture();
    let sid = bot(&fx, "held-write-fails").session_id;
    hold(&fx, sid, "first", HOLD_COMPACTION, None);
    let second = hold(&fx, sid, "second", HOLD_COMPACTION, None);
    fail_writes_of(&fx, "first");
    tokio::time::timeout(Duration::from_secs(5), deliver_through(fx.state.clone(), sid, second))
        .await
        .expect("delivery gives up");
    assert_eq!(waiting_list(&fx.state, sid).len(), 2);
}

#[tokio::test]
async fn quota_held_messages_are_stored_on_stop_with_their_via() {
    let fx = fixture();
    let sid = bot(&fx, "quota-stop").session_id;
    let id = hold(&fx, sid, "after the reset", HOLD_QUOTA_RESET, Some("automation"));
    crate::session_stop::stop_session(&fx.state, sid).await.unwrap();
    assert_eq!(count(&fx, sid, "after the reset"), 1);
    assert_eq!(fx.state.db.get_message_via(id).unwrap().as_deref(), Some("automation"));
    assert!(waiting_list(&fx.state, sid).is_empty());
}

#[tokio::test]
async fn a_message_taken_back_stays_out() {
    let fx = fixture();
    let sid = bot(&fx, "taken-back").session_id;
    let id = hold(&fx, sid, "never mind", HOLD_COMPACTION, None);
    remove(&fx.state, sid, id);
    keep_unanswered(&fx.state, sid, &[("never mind".into(), Some(id))], "test");
    assert_eq!(count(&fx, sid, "never mind"), 0);
}

/// A compaction of `bot` waiting at the summary model.
async fn compacting(fx: &Fixture, bot: &BotRecord) -> tokio::task::JoinHandle<()> {
    *fx.model.summary_gate.lock().unwrap() = Some(Arc::new(Semaphore::new(0)));
    let (state, id) = (fx.state.clone(), bot.id.clone());
    let run = tokio::spawn(async move {
        let _ = crate::bot_compactor::compact_bot_session(&state, &id).await;
    });
    until("summary requested", || !fx.calls(Kind::Summary).is_empty()).await;
    run
}

#[tokio::test]
async fn stopping_a_parent_stores_what_a_compacting_child_holds() {
    let fx = fixture();
    let child = bot(&fx, "compacting-child");
    let parent = Session::new("Code", crate::bot_context_test_support::PROJECT, None);
    fx.state.db.insert_session(&parent).unwrap();
    fx.state
        .db
        .lock()
        .execute(
            "UPDATE sessions SET parent_session_id = ?1 WHERE id = ?2",
            rusqlite::params![parent.id.0, child.session_id.0],
        )
        .unwrap();
    let run = compacting(&fx, &child).await;
    let turn = queued(&fx, child.session_id, MessageId::new(), "for the child");
    until("held", || waiting_list(&fx.state, child.session_id).len() == 1).await;

    crate::session_stop::stop_session(&fx.state, parent.id).await.unwrap();
    run.await.unwrap();
    turn.await.unwrap();
    assert_eq!(count(&fx, child.session_id, "for the child"), 1);
    assert_eq!(turns(&fx), 0);
}

#[tokio::test]
async fn stopping_a_model_switch_stores_the_waiting_messages() {
    let fx = fixture();
    let bot = bot(&fx, "switching");
    let sid = bot.session_id;
    let run = compacting(&fx, &bot).await;
    let _switch = crate::migration_state::MigrationGuard::start(
        fx.state.clone(),
        sid,
        crate::migration_state::ActiveMigration {
            from: "a".into(),
            from_key: "native".into(),
            to: "b".into(),
            to_key: "codex".into(),
            model: None,
            strategy: "summarize".into(),
            summary_model: None,
            headline: "switching".into(),
        },
    );
    let turn = queued(&fx, sid, MessageId::new(), "sent while switching");
    until("held", || waiting_list(&fx.state, sid).len() == 1).await;

    let pending = crate::session_stop::begin_user_stop(&fx.state, sid).unwrap();
    crate::session_stop::finish_stop(&fx.state, pending).await;
    run.await.unwrap();
    turn.await.unwrap();
    assert_eq!(count(&fx, sid, "sent while switching"), 1);
    assert!(waiting_list(&fx.state, sid).is_empty());
    assert_eq!(turns(&fx), 0);
}
