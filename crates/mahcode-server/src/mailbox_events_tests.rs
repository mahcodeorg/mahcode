use std::time::Instant;

use chrono::Utc;
use mahcode_core::{MessageId, SystemEvent};
use serde_json::json;
use tokio::sync::broadcast::Receiver;
use tokio::task::JoinSet;

use super::*;
use crate::mailbox::{self, MailboxInput};
use crate::mailbox_test_support::{FILE, World, git, on};

/// The bots named by the mailbox events published since the last call.
fn drain(events: &mut Receiver<SystemEvent>) -> Vec<String> {
    std::iter::from_fn(|| events.try_recv().ok())
        .filter_map(|event| match event {
            SystemEvent::MailboxChanged { bot_id } => Some(bot_id),
            _ => None,
        })
        .collect()
}

async fn enabled() -> (World, Receiver<SystemEvent>) {
    let world = World::new();
    world.enable().await;
    let events = world.fx.state.event_bus.subscribe();
    (world, events)
}

async fn tick(world: &World) -> Vec<Report> {
    let mut running = JoinSet::new();
    start_due(&world.fx.state, Utc::now().timestamp_millis(), &mut running);
    let mut reports = Vec::new();
    while let Some(report) = running.join_next().await {
        reports.push(report.unwrap());
    }
    reports
}

#[tokio::test]
async fn a_check_is_announced_when_it_starts_and_when_it_ends() {
    let (world, mut events) = enabled().await;
    let id = world.record().id;
    let state = world.fx.state.clone();
    let source = Source::Fetch {
        since: Instant::now(),
        scheduled: true,
    };
    let task = {
        let id = id.clone();
        tokio::spawn(async move { check(&state, &id, source).await })
    };
    // One thread: the check cannot go on until this test waits again.
    assert!(matches!(
        events.recv().await.unwrap(),
        SystemEvent::MailboxChanged { bot_id } if bot_id == "b1"
    ));
    assert!(mailbox::view(&world.record()).checking);
    assert_eq!(task.await.unwrap(), Report::NothingNew);
    assert_eq!(drain(&mut events), ["b1"]);
    assert!(!mailbox::view(&world.record()).checking);
}

#[tokio::test]
async fn an_incoming_entry_a_failure_and_the_recovery_are_announced() {
    let (world, mut events) = enabled().await;
    world.they_write("### hello");
    assert_eq!(world.check().await, Report::Sent(1));
    assert_eq!(drain(&mut events), ["b1", "b1"]);
    assert_eq!(
        mailbox::view(&world.record()).last_change.unwrap().author,
        "Them"
    );

    git(
        &world.ours,
        &["remote", "set-url", "origin", "/nowhere.git"],
    );
    assert!(matches!(world.check().await, Report::Failed(_)));
    assert_eq!(drain(&mut events), ["b1", "b1"]);
    assert!(mailbox::view(&world.record()).last_error.is_some());

    let remote = world.remote.to_str().unwrap();
    git(&world.ours, &["remote", "set-url", "origin", remote]);
    assert_eq!(world.check().await, Report::NothingNew);
    assert_eq!(drain(&mut events), ["b1", "b1"]);
    assert_eq!(mailbox::view(&world.record()).last_error, None);
}

#[tokio::test]
async fn an_idle_tick_says_nothing() {
    let (world, mut events) = enabled().await;
    assert!(tick(&world).await.is_empty());
    assert!(drain(&mut events).is_empty());
}

#[tokio::test]
async fn waiting_is_announced_once_and_so_is_the_later_delivery() {
    let (world, mut events) = enabled().await;
    world.they_write("### while busy");
    let lock = world.fx.state.db.turn_lock(world.bot.session_id);
    let turn = lock.lock().await;
    assert_eq!(world_check_busy(&world).await, Report::Waiting(1));
    assert_eq!(drain(&mut events), ["b1", "b1"]);
    assert!(mailbox::view(&world.record()).waiting);
    // Ticks while the bot stays busy, also with a message on its way.
    assert!(tick(&world).await.is_empty());
    let mut record = world.record();
    record.pending_message_id = Some(MessageId::new().0.to_string());
    world.fx.state.db.put_mailbox(&record).unwrap();
    assert_eq!(tick(&world).await, [Report::Sending]);
    assert_eq!(tick(&world).await, [Report::Sending]);
    assert!(drain(&mut events).is_empty());
    record.pending_message_id = None;
    world.fx.state.db.put_mailbox(&record).unwrap();
    drop(turn);
    assert_eq!(tick(&world).await, [Report::Sent(1)]);
    assert_eq!(drain(&mut events), ["b1"]);
}

/// `World::check` waits for the bot's turn to end, which a held lock never does.
async fn world_check_busy(world: &World) -> Report {
    let source = Source::Fetch {
        since: Instant::now(),
        scheduled: true,
    };
    check(&world.fx.state, &world.record().id, source).await
}

#[tokio::test]
async fn settings_changes_are_announced_also_to_the_bot_that_lost_the_file() {
    let (world, mut events) = enabled().await;
    let edit = MailboxInput {
        instructions: Some("Be brief.".into()),
        ..MailboxInput::default()
    };
    world.save(&world.bot, edit).await.unwrap();
    assert_eq!(drain(&mut events), ["b1"]);

    let other = world.fx.bot("b2", false);
    let take = MailboxInput {
        take_over: Some(true),
        ..on(FILE)
    };
    world.save(&other, take).await.unwrap();
    assert_eq!(drain(&mut events), ["b2", "b1"]);

    // The `bot_update` tool.
    mailbox::apply_from_tool(&world.fx.state, &other, &json!({ "enabled": false }), None)
        .await
        .unwrap();
    assert_eq!(drain(&mut events), ["b2"]);
    assert!(mailbox::remove(&world.fx.state, &other).unwrap());
    assert_eq!(drain(&mut events), ["b2"]);
    assert!(!mailbox::remove(&world.fx.state, &other).unwrap());
    assert!(drain(&mut events).is_empty());
}

#[test]
fn the_event_reaches_every_client_and_names_no_session() {
    let event = SystemEvent::MailboxChanged {
        bot_id: "b1".into(),
    };
    assert!(crate::ws::is_global_event(&event));
    assert_eq!(crate::ws::event_session_id(&event), None);
    assert_eq!(
        serde_json::to_value(&event).unwrap(),
        json!({ "type": "mailbox_changed", "bot_id": "b1" })
    );
}
