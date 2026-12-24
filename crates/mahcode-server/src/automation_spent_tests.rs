//! Removal of one-time schedules after they have run.

use std::str::FromStr;
use std::time::Duration as StdDuration;

use chrono::{DateTime, Duration, Utc};
use mahcode_core::{Message, MessageId, Role, Session, SessionId, SessionStatus, SystemEvent};
use serde_json::{Value, json};

use super::*;
use crate::automation_test_support::{PROJECT, harness, input};
use crate::automations::{create, parse_patch, update};
use crate::db_bots::{BotRecord, DEFAULT_AUTO_COMPACT_TOKENS, DEFAULT_KEEP_RECENT_TURNS};

fn once_at(at: DateTime<Utc>) -> Value {
    json!({"type": "once", "at": at.to_rfc3339()})
}

fn make(state: &AppState, schedule: Value, extra: Value) -> AutomationRecord {
    let mut map = input(schedule);
    for (k, v) in extra.as_object().unwrap() {
        map.insert(k.clone(), v.clone());
    }
    create(state, parse_patch(&map, true, &[]).unwrap(), Utc::now()).unwrap()
}

/// A one-time schedule due in an hour, and a tick time just after it.
fn once(state: &AppState, extra: Value) -> (AutomationRecord, DateTime<Utc>) {
    let at = Utc::now() + Duration::hours(1);
    (make(state, once_at(at), extra), at + Duration::seconds(1))
}

fn get(state: &AppState, record: &AutomationRecord) -> Option<AutomationRecord> {
    state.db.get_automation(&record.id).unwrap()
}

fn runs(state: &AppState, record: &AutomationRecord) -> Vec<AutomationRunRecord> {
    state.db.list_automation_runs(&record.id, 100).unwrap()
}

fn edit(state: &AppState, record: &AutomationRecord, patch: Value) {
    let patch = parse_patch(patch.as_object().unwrap(), true, &[]).unwrap();
    // Later than any run started by these tests, including ticks in the future.
    update(state, &record.id, patch, Utc::now() + Duration::hours(2)).unwrap();
}

async fn wait_until(what: &str, done: impl Fn() -> bool) {
    for _ in 0..400 {
        if done() {
            return;
        }
        tokio::time::sleep(StdDuration::from_millis(25)).await;
    }
    panic!("timed out: {what}");
}

async fn wait_removed(state: &AppState, record: &AutomationRecord) {
    wait_until("removal", || get(state, record).is_none()).await;
}

async fn wait_finished(state: &AppState, run_id: &str) {
    wait_until("run end", || {
        state.db.get_automation_run(run_id).unwrap().is_none_or(|run| run.status != "running")
    })
    .await;
}

/// The only run, once finished; the schedule must still be there, paused.
async fn assert_kept(state: &AppState, record: &AutomationRecord) -> AutomationRunRecord {
    let id = runs(state, record)[0].id.clone();
    wait_finished(state, &id).await;
    let after = get(state, record).expect("schedule kept");
    assert!(!after.enabled);
    state.db.get_automation_run(&id).unwrap().unwrap()
}

fn idle_session(state: &AppState) -> Session {
    let session = Session { status: SessionStatus::Idle, ..Session::new("Code", PROJECT, None) };
    state.db.insert_session(&session).unwrap();
    session
}

fn insert_bot(state: &AppState) -> BotRecord {
    let session = idle_session(state);
    let now = Utc::now().timestamp_millis();
    let bot = BotRecord {
        id: uuid::Uuid::new_v4().to_string(),
        project_id: PROJECT.into(),
        session_id: session.id,
        name: "Bot".into(),
        description: String::new(),
        icon: "bot".into(),
        color: "purple".into(),
        instructions: String::new(),
        compactor_model: None,
        compactor_prompt: None,
        auto_compact_tokens: Some(DEFAULT_AUTO_COMPACT_TOKENS),
        auto_compact_on_idle: false,
        keep_recent_turns: DEFAULT_KEEP_RECENT_TURNS,
        context_enabled: false,
        quota_resume_enabled: false,
        kind: Default::default(),
        permissions: None,
        folder_created: false,
        created_at: now,
        updated_at: now,
    };
    state.db.insert_bot(&bot).unwrap();
    bot
}

fn message(state: &AppState, session_id: SessionId, role: Role) -> MessageId {
    let id = MessageId::new();
    state
        .db
        .insert_message(&Message {
            id,
            session_id,
            role,
            content: "hello".into(),
            tool_calls: vec![],
            tool_results: vec![],
            thinking: None,
            token_usage: None,
            created_at: Utc::now(),
        })
        .unwrap();
    id
}

/// A run of `record`'s own due time, as left behind by an earlier daemon.
fn stored_run(state: &AppState, record: &AutomationRecord, trigger: &str, status: &str) -> AutomationRunRecord {
    let at = record.next_run_at.unwrap();
    let run = new_run(&record.id, trigger, at, Utc::now(), status, None);
    state.db.insert_automation_run(&run).unwrap();
    run
}

fn pause(state: &AppState, record: &AutomationRecord) {
    state.db.set_automation_next_run(&record.id, None, false).unwrap();
}

#[tokio::test]
async fn delivered_run_removes_schedule_and_keeps_the_session() {
    let h = harness();
    let (record, due) = once(&h.state, json!({}));
    let mut events = h.state.event_bus.subscribe();
    tick(&h.state, due);
    // No model is configured: the turn fails, but the prompt was delivered.
    wait_removed(&h.state, &record).await;
    assert!(runs(&h.state, &record).is_empty());
    let (mut order, mut session_id) = (Vec::new(), None);
    while let Ok(event) = events.try_recv() {
        match event {
            SystemEvent::AutomationRun { status, session_id: id, .. } => {
                session_id = session_id.or(id);
                order.push(status);
            }
            SystemEvent::AutomationUpdated { deleted: true, .. } => order.push("deleted".into()),
            SystemEvent::AutomationUpdated { .. } => assert!(!order.contains(&"deleted".into())),
            _ => {}
        }
    }
    assert_eq!(order[order.len() - 2..], ["failed".to_string(), "deleted".to_string()]);
    let id = SessionId::from_str(&session_id.unwrap()).unwrap();
    let session = h.state.db.get_session(&id).unwrap().expect("session kept");
    assert_eq!(session.automation_id.as_deref(), Some(record.id.as_str()));
}

#[tokio::test]
async fn delivered_bot_ping_removes_schedule() {
    let h = harness();
    let bot = insert_bot(&h.state);
    let (record, due) = once(&h.state, json!({"target_bot_id": bot.id}));
    tick(&h.state, due);
    wait_removed(&h.state, &record).await;
    let messages = h.state.db.list_messages(&bot.session_id).unwrap();
    assert!(messages.iter().any(|m| m.role == Role::User));
}

#[tokio::test]
async fn catch_up_run_once_removes_and_recurring_stays() {
    let h = harness();
    let (record, due) = once(&h.state, json!({"catch_up": "run_once"}));
    let cron = make(&h.state, json!({"type": "cron", "expr": "0 * * * *"}), json!({"catch_up": "run_once"}));
    h.state.db.set_automation_next_run(&cron.id, Some(due), true).unwrap();
    tick(&h.state, due + Duration::hours(1));
    let cron_run = runs(&h.state, &cron)[0].id.clone();
    wait_removed(&h.state, &record).await;
    wait_finished(&h.state, &cron_run).await;
    remove_spent(&h.state);
    assert!(get(&h.state, &cron).unwrap().enabled);
}

#[tokio::test]
async fn missed_or_overlap_skipped_schedule_stays() {
    let h = harness();
    let (missed, due) = once(&h.state, json!({"catch_up": "skip"}));
    tick(&h.state, due + Duration::hours(1));
    assert_eq!(assert_kept(&h.state, &missed).await.status, "skipped");

    let (busy, due) = once(&h.state, json!({}));
    let session = Session { status: SessionStatus::Running, ..Session::new("Code", PROJECT, None) };
    h.state.db.insert_session(&session).unwrap();
    let mut manual = new_run(&busy.id, "manual", Utc::now(), Utc::now(), "running", None);
    manual.session_id = Some(session.id.to_string());
    h.state.db.insert_automation_run(&manual).unwrap();
    tick(&h.state, due);
    assert!(runs(&h.state, &busy).iter().any(|run| run.status == "skipped"));
    h.state.db.finish_automation_run(&manual.id, "succeeded", None, Utc::now()).unwrap();
    remove_spent(&h.state);
    assert!(get(&h.state, &busy).is_some());
}

#[tokio::test]
async fn missing_target_bot_keeps_schedule_with_error() {
    let h = harness();
    let (record, due) = once(&h.state, json!({}));
    let mut broken = record.clone();
    broken.target_bot_id = Some("gone".into());
    h.state.db.update_automation(&broken).unwrap();
    tick(&h.state, due);
    let run = assert_kept(&h.state, &record).await;
    assert_eq!(run.status, "failed");
    assert!(run.error.unwrap().contains("target bot not found"));
}

#[tokio::test]
async fn invalid_schedule_is_kept() {
    let h = harness();
    let (record, due) = once(&h.state, json!({}));
    let mut broken = record.clone();
    broken.schedule_json = json!({"type": "once", "at": "soon"}).to_string();
    h.state.db.update_automation(&broken).unwrap();
    tick(&h.state, due);
    remove_spent(&h.state);
    assert_eq!(assert_kept(&h.state, &record).await.status, "failed");
}

#[tokio::test]
async fn ping_discarded_before_delivery_keeps_schedule() {
    let h = harness();
    let bot = insert_bot(&h.state);
    let (record, due) = once(&h.state, json!({"target_bot_id": bot.id}));
    // Another turn holds the bot, so the ping queues and a stop discards it.
    let lock = h.state.db.turn_lock(bot.session_id);
    let guard = lock.lock().await;
    tick(&h.state, due);
    wait_until("queued ping", || h.state.db.turn_queue_depth(bot.session_id) > 0).await;
    crate::session_stop::stop_session(&h.state, bot.session_id).await.unwrap();
    drop(guard);
    let run = assert_kept(&h.state, &record).await;
    assert_eq!(run.status, "failed");
    assert!(run.error.is_some());
}

#[tokio::test]
async fn manual_run_before_due_does_not_remove() {
    let h = harness();
    let (record, due) = once(&h.state, json!({}));
    let manual = run_now(&h.state, &record.id, Utc::now()).unwrap();
    wait_finished(&h.state, &manual.id).await;
    remove_spent(&h.state);
    assert!(get(&h.state, &record).unwrap().enabled);
    tick(&h.state, due);
    wait_removed(&h.state, &record).await;
}

#[tokio::test]
async fn schedule_changed_during_its_run_stays() {
    let h = harness();
    let later = once_at(Utc::now() + Duration::days(2));
    for patch in [
        json!({"name": "Renamed"}),
        json!({"schedule": {"type": "interval", "every_seconds": 3600}}),
        json!({"schedule": later, "enabled": true}),
    ] {
        let (record, _) = once(&h.state, json!({}));
        let run = stored_run(&h.state, &record, "schedule", "running");
        let session = idle_session(&h.state);
        h.state.db.set_automation_run_session(&run.id, &session.id.to_string()).unwrap();
        let id = message(&h.state, session.id, Role::User);
        h.state.db.set_automation_run_message(&run.id, id).unwrap();
        pause(&h.state, &record);
        edit(&h.state, &record, patch.clone());
        reconcile(&h.state);
        assert!(get(&h.state, &record).is_some(), "{patch}");
    }
}

#[tokio::test]
async fn removal_waits_for_every_running_run() {
    let h = harness();
    let (record, _) = once(&h.state, json!({}));
    stored_run(&h.state, &record, "schedule", "succeeded");
    let manual = stored_run(&h.state, &record, "manual", "running");
    pause(&h.state, &record);
    remove_spent(&h.state);
    assert!(get(&h.state, &record).is_some());
    finish(&h.state, &manual.id, "failed", Some("boom"));
    assert!(get(&h.state, &record).is_none());
}

#[tokio::test]
async fn reconcile_after_restart_follows_delivery() {
    let h = harness();
    for delivered in [true, false] {
        let (record, _) = once(&h.state, json!({}));
        let session = idle_session(&h.state);
        // Earlier chat makes the session itself look completed.
        let earlier = message(&h.state, session.id, Role::User);
        message(&h.state, session.id, Role::Assistant);
        let run = stored_run(&h.state, &record, "schedule", "running");
        h.state.db.set_automation_run_session(&run.id, &session.id.to_string()).unwrap();
        let prompt = if delivered { earlier } else { MessageId::new() };
        h.state.db.set_automation_run_message(&run.id, prompt).unwrap();
        pause(&h.state, &record);
        reconcile(&h.state);
        assert_eq!(get(&h.state, &record).is_none(), delivered);
        if !delivered {
            let run = h.state.db.get_automation_run(&run.id).unwrap().unwrap();
            assert_eq!(run.error.as_deref(), Some("the prompt was never delivered"));
        }
    }
}

#[tokio::test]
async fn startup_clears_only_old_runs_known_to_have_delivered() {
    let h = harness();
    let (succeeded, _) = once(&h.state, json!({}));
    stored_run(&h.state, &succeeded, "schedule", "succeeded");
    pause(&h.state, &succeeded);
    let (failed, _) = once(&h.state, json!({}));
    stored_run(&h.state, &failed, "schedule", "failed");
    pause(&h.state, &failed);
    let (paused, _) = once(&h.state, json!({}));
    stored_run(&h.state, &paused, "manual", "succeeded");
    pause(&h.state, &paused);
    // Ran for an earlier time, then was given a new one and paused.
    let (rescheduled, _) = once(&h.state, json!({}));
    let earlier = Utc::now() - Duration::days(1);
    let old = new_run(&rescheduled.id, "schedule", earlier, Utc::now(), "succeeded", None);
    h.state.db.insert_automation_run(&old).unwrap();
    pause(&h.state, &rescheduled);

    remove_spent(&h.state);
    assert!(get(&h.state, &succeeded).is_none());
    for kept in [&failed, &paused, &rescheduled] {
        assert!(get(&h.state, kept).is_some(), "{}", kept.id);
    }
}
