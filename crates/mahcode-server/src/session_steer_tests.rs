//! Unit tests for [`super::begin_steer`] / [`super::PendingSteer::finish`]
//! against a fake runner registered in `active_steers`.

use std::time::Duration;

use mahcode_agent::{CancellationToken, SkillRegistry, SteerInput};
use mahcode_core::{Message, MessageId, Session, SessionId};
use tokio::sync::mpsc::UnboundedReceiver;

use super::{NO_ACTIVE_TURN, REJECTED_BY_TURN, SteerOutcome, SteerStart, begin_steer};
use crate::AppState;
use crate::automation_test_support::{Harness, PROJECT, harness};
use crate::db::SessionStopSource;
use crate::routes::ActiveSteerSession;

fn session(state: &AppState) -> SessionId {
    state
        .db
        .insert_session(&Session::new("test-agent", PROJECT, None))
        .unwrap()
}

/// Register a fake running turn; returns the runner's steer receiver.
fn register_turn(
    harness: &Harness,
    session_id: SessionId,
    cancel: Option<CancellationToken>,
) -> UnboundedReceiver<SteerInput> {
    let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
    harness.state.active_steers.write().unwrap().insert(
        session_id,
        ActiveSteerSession {
            sender: tx,
            waiting: Default::default(),
            forceable: true,
            skills: SkillRegistry::discover(harness.dir.path()),
        },
    );
    if let Some(token) = cancel {
        harness
            .state
            .active_cancellations
            .write()
            .unwrap()
            .insert(session_id, token);
    }
    rx
}

/// Act like the runner's `apply_steer`: ask for persistence, then ack.
async fn runner_applies(rx: &mut UnboundedReceiver<SteerInput>) -> bool {
    let input = tokio::time::timeout(Duration::from_secs(5), rx.recv())
        .await
        .unwrap()
        .unwrap();
    let (persisted_tx, persisted_rx) = tokio::sync::oneshot::channel();
    input.persistence_request.send(persisted_tx).unwrap();
    let persisted = persisted_rx.await.unwrap();
    input.acknowledgment.send(persisted).unwrap();
    persisted
}

fn count_id(state: &AppState, session_id: SessionId, id: MessageId) -> usize {
    state
        .db
        .list_messages(&session_id)
        .unwrap()
        .iter()
        .filter(|message| message.id == id)
        .count()
}

async fn finish(start: SteerStart) -> SteerOutcome {
    match start {
        SteerStart::Pending(pending) => pending.finish().await,
        SteerStart::Done(outcome) => outcome,
    }
}

#[tokio::test]
async fn no_registered_turn_is_no_active_turn() {
    let harness = harness();
    let session_id = session(&harness.state);
    let start = begin_steer(&harness.state, session_id, MessageId::new(), "hi".into(), false);
    assert!(matches!(
        start,
        SteerStart::Done(SteerOutcome::NoActiveTurn)
    ));
    assert_eq!(
        NO_ACTIVE_TURN,
        "the active turn has finished accepting input"
    );
}

#[tokio::test]
async fn already_persisted_id_is_accepted_without_a_turn() {
    let harness = harness();
    let session_id = session(&harness.state);
    let steer_id = MessageId::new();
    let mut message = Message::user(session_id, "replayed");
    message.id = steer_id;
    harness.state.db.insert_message_once(&message).unwrap();
    let start = begin_steer(&harness.state, session_id, steer_id, "replayed".into(), false);
    assert!(matches!(start, SteerStart::Done(SteerOutcome::Accepted)));
    assert_eq!(count_id(&harness.state, session_id, steer_id), 1);
}

#[tokio::test]
async fn live_turn_accepts_persists_once_and_clears_latch() {
    let harness = harness();
    let state = &harness.state;
    let session_id = session(state);
    state
        .db
        .set_stop_latch(&session_id, SessionStopSource::ManualUser)
        .unwrap();
    let mut rx = register_turn(&harness, session_id, Some(CancellationToken::new()));
    let steer_id = MessageId::new();
    let start = begin_steer(state, session_id, steer_id, "correction".into(), false);
    let runner = tokio::spawn(async move { runner_applies(&mut rx).await });
    assert_eq!(finish(start).await, SteerOutcome::Accepted);
    assert!(runner.await.unwrap());
    assert_eq!(count_id(state, session_id, steer_id), 1);
    assert!(!state.db.has_stop_latch(&session_id).unwrap());
}

#[tokio::test]
async fn closed_runner_channel_is_no_active_turn() {
    let harness = harness();
    let session_id = session(&harness.state);
    drop(register_turn(&harness, session_id, None));
    let start = begin_steer(&harness.state, session_id, MessageId::new(), "late".into(), false);
    assert!(matches!(
        start,
        SteerStart::Done(SteerOutcome::NoActiveTurn)
    ));
}

#[tokio::test]
async fn turn_that_finished_without_taking_it_rejects() {
    let harness = harness();
    let state = &harness.state;
    let session_id = session(state);
    let mut rx = register_turn(&harness, session_id, None);
    let steer_id = MessageId::new();
    let start = begin_steer(state, session_id, steer_id, "late".into(), false);
    // The runner's end-of-turn drain acks `false` without persisting.
    let input = rx.recv().await.unwrap();
    input.acknowledgment.send(false).unwrap();
    drop(input.persistence_request);
    assert_eq!(
        finish(start).await,
        SteerOutcome::Rejected(REJECTED_BY_TURN.to_string())
    );
    assert_eq!(count_id(state, session_id, steer_id), 0);
}

#[tokio::test]
async fn stopped_turn_never_receives_the_steer() {
    let harness = harness();
    let state = &harness.state;
    let session_id = session(state);
    let token = CancellationToken::new();
    token.cancel();
    let mut rx = register_turn(&harness, session_id, Some(token));
    let start = begin_steer(state, session_id, MessageId::new(), "after stop".into(), false);
    assert!(matches!(
        start,
        SteerStart::Done(SteerOutcome::NoActiveTurn)
    ));
    assert!(rx.try_recv().is_err(), "the runner never sees it");
}

#[tokio::test]
async fn stop_after_hand_off_refuses_persistence_and_keeps_latch() {
    let harness = harness();
    let state = &harness.state;
    let session_id = session(state);
    let token = CancellationToken::new();
    let mut rx = register_turn(&harness, session_id, Some(token.clone()));
    let steer_id = MessageId::new();
    let start = begin_steer(state, session_id, steer_id, "racing a stop".into(), false);
    assert!(matches!(start, SteerStart::Pending(_)));
    state
        .db
        .set_stop_latch(&session_id, SessionStopSource::ManualUser)
        .unwrap();
    token.cancel();
    let runner = tokio::spawn(async move { runner_applies(&mut rx).await });
    assert_eq!(
        finish(start).await,
        SteerOutcome::Rejected(REJECTED_BY_TURN.to_string())
    );
    assert!(!runner.await.unwrap(), "persistence was refused");
    assert_eq!(count_id(state, session_id, steer_id), 0);
    assert_eq!(
        state.db.stop_latch_source(&session_id).unwrap(),
        Some(SessionStopSource::ManualUser),
        "a steer racing a stop does not resurrect the session"
    );
}

#[tokio::test]
async fn an_agent_steer_the_turn_never_took_survives_a_restart() {
    let harness = harness();
    let state = &harness.state;
    let session_id = session(state);
    let _rx = register_turn(&harness, session_id, None);
    let (agent, person) = (MessageId::new(), MessageId::new());
    let _agent = begin_steer(state, session_id, agent, "report".into(), false);
    let _person = begin_steer(state, session_id, person, "typed".into(), true);

    crate::held_messages::resume(state);
    assert_eq!(count_id(state, session_id, agent), 1);
    assert_eq!(count_id(state, session_id, person), 0, "the client still has it");
}

#[tokio::test]
async fn a_taken_agent_steer_leaves_no_copy() {
    let harness = harness();
    let state = &harness.state;
    let session_id = session(state);
    let mut rx = register_turn(&harness, session_id, None);
    let id = MessageId::new();
    let start = begin_steer(state, session_id, id, "report".into(), false);
    let runner = tokio::spawn(async move { runner_applies(&mut rx).await });
    assert_eq!(finish(start).await, SteerOutcome::Accepted);
    runner.await.unwrap();
    assert!(state.db.waiting_copy(session_id, id).unwrap().is_none());
}
