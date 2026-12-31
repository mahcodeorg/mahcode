//! Events that have to wait: for a compaction, for the end of a burst, for
//! subagents.

use std::time::Duration;

use mahcode_agent::utility_queue::Urgency;
use mahcode_core::{SessionId, SessionStatus};

use super::notifier::Timing;
use super::notifier_tests::{GRACE, World, push, world, world_with};
use crate::bot_compactor::CompactionRunGuard;

fn compact(world: &World, id: SessionId, previous: SessionStatus) -> CompactionRunGuard {
    CompactionRunGuard::start(&world.harness.state, id, previous, Urgency::background())
}

fn done(guard: CompactionRunGuard) {
    guard.finish(10, 2, 100, 10, "summary".into());
}

#[tokio::test]
async fn a_compaction_right_after_the_turn_does_not_swallow_the_push() {
    let world = world().await;
    // One compaction starts after the notifier has seen the turn end, one
    // before it could.
    let seen = world.session(None);
    let unseen = world.session(None);
    world.finish(seen);
    tokio::time::sleep(Duration::from_millis(50)).await;
    let first = compact(&world, seen, SessionStatus::Idle);
    world.finish(unseen);
    let second = compact(&world, unseen, SessionStatus::Idle);
    assert_eq!(world.pushes().await, []);
    done(first);
    done(second);
    let mut pushes = world.pushes().await;
    pushes.sort();
    let mut expected = [push("turn_finished", seen), push("turn_finished", unseen)];
    expected.sort();
    assert_eq!(pushes, expected);
}

#[tokio::test]
async fn a_failed_turn_stays_failed_through_a_compaction() {
    let world = world().await;
    let id = world.session(None);
    world.end_turn(id, SessionStatus::Idle, "failed");
    tokio::time::sleep(Duration::from_millis(50)).await;
    let guard = compact(&world, id, SessionStatus::Idle);
    tokio::time::sleep(GRACE * 3).await;
    done(guard);
    assert_eq!(world.pushes().await, [push("turn_failed", id)]);
}

#[tokio::test]
async fn a_compaction_after_the_push_gives_no_second_one() {
    let world = world_with(Timing {
        grace: GRACE,
        burst: Duration::from_millis(200),
        compaction: Duration::from_secs(30),
    })
    .await;
    let id = world.session(None);
    world.finish(id);
    tokio::time::sleep(GRACE * 3).await;
    done(compact(&world, id, SessionStatus::Idle));
    assert_eq!(world.pushes().await, [push("turn_finished", id)]);
}

#[tokio::test]
async fn the_wait_for_a_compaction_ends() {
    let world = world_with(Timing {
        grace: GRACE,
        burst: Duration::from_secs(30),
        compaction: Duration::from_millis(300),
    })
    .await;
    let id = world.session(None);
    world.finish(id);
    let guard = compact(&world, id, SessionStatus::Idle);
    tokio::time::sleep(Duration::from_millis(800)).await;
    done(guard);
    assert_eq!(world.pushes().await, []);
}

#[tokio::test]
async fn a_second_question_in_a_burst_is_sent_after_it() {
    let world = world_with(Timing {
        grace: GRACE,
        burst: Duration::from_secs(1),
        compaction: Duration::from_secs(30),
    })
    .await;
    let state = &world.harness.state;
    let id = world.session(None);
    let first = world.ask(id);
    tokio::time::sleep(GRACE * 2).await;
    state
        .db
        .answer_question_call(&id, first, "call", "this")
        .unwrap();
    world.ask(id);
    tokio::time::sleep(GRACE * 2).await;
    assert_eq!(world.pushes().await.len(), 2);
}

#[tokio::test]
async fn an_answered_subagent_does_not_take_the_other_ones_question_away() {
    let world = world().await;
    let state = &world.harness.state;
    let top = world.session(None);
    let waiting = world.session(Some(top));
    let answered = world.session(Some(top));
    world.ask(waiting);
    let message = world.ask(answered);
    state
        .db
        .answer_question_call(&answered, message, "call", "this")
        .unwrap();
    assert_eq!(world.pushes().await, [push("needs_input", top)]);
}

#[tokio::test]
async fn no_finished_while_subagents_run() {
    let world = world().await;
    let db = &world.harness.state.db;
    let top = world.session(None);
    let child = world.session(Some(top));
    let grandchild = world.session(Some(child));
    db.update_session_status(&child, SessionStatus::Completed)
        .unwrap();
    world.finish(top);
    assert_eq!(world.pushes().await, []);

    // The turn that follows the subagents says it.
    db.update_session_status(&grandchild, SessionStatus::Completed)
        .unwrap();
    world.finish(top);
    assert_eq!(world.pushes().await, [push("turn_finished", top)]);
}

#[tokio::test]
async fn owned_sessions_and_failures_are_not_held_back() {
    let world = world().await;
    let db = &world.harness.state.db;
    let owner = world.session(None);
    let owned = world.session(None);
    db.set_session_owner(&owned, Some(&owner)).unwrap();
    let failed = world.session(None);
    world.session(Some(failed));
    world.finish(owner);
    world.end_turn(failed, SessionStatus::Faulted, "failed");
    let mut pushes = world.pushes().await;
    pushes.sort();
    let mut expected = [push("turn_failed", failed), push("turn_finished", owner)];
    expected.sort();
    assert_eq!(pushes, expected);
}

#[tokio::test]
async fn without_a_device_nothing_is_looked_up_or_kept() {
    let world = world().await;
    let db = &world.harness.state.db;
    let device = db.push_devices().unwrap().remove(0);
    db.delete_push_device(&device.id).unwrap();
    let id = world.session(None);
    world.finish(id);
    tokio::time::sleep(Duration::from_millis(50)).await;
    // A device that comes within the grace period gets nothing of before.
    db.register_push_device(super::db::PushRegistration {
        platform: device.platform,
        token: &device.token,
        app_id: &device.app_id,
        environment: device.environment,
        device_name: None,
        include_title: None,
        kinds: None,
        relay_device_id: None,
    })
    .unwrap();
    assert_eq!(world.pushes().await, []);
}
