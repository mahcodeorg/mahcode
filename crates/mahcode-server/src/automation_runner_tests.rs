use std::time::Duration as StdDuration;

use chrono::{Duration, Utc};
use mahcode_core::{Message, MessageId, Role, Session, SessionStatus};
use serde_json::{Value, json};

use super::*;
use crate::automation_test_support::{PROJECT, harness, input};
use crate::automations::{create, parse_patch};

fn make(state: &AppState, extra: Value) -> AutomationRecord {
    let mut map = input(json!({"type": "cron", "expr": "0 * * * *", "timezone": "UTC"}));
    for (k, v) in extra.as_object().unwrap() {
        map.insert(k.clone(), v.clone());
    }
    create(state, parse_patch(&map, true, &[]).unwrap(), Utc::now()).unwrap()
}

fn due(state: &AppState, record: &AutomationRecord, ago: Duration) {
    state.db.set_automation_next_run(&record.id, Some(Utc::now() - ago), true).unwrap();
}

fn runs(state: &AppState, record: &AutomationRecord) -> Vec<AutomationRunRecord> {
    state.db.list_automation_runs(&record.id, 100).unwrap()
}

async fn wait_finished(state: &AppState, run_id: &str) -> AutomationRunRecord {
    for _ in 0..200 {
        let run = state.db.get_automation_run(run_id).unwrap().unwrap();
        if run.status != "running" {
            return run;
        }
        tokio::time::sleep(StdDuration::from_millis(25)).await;
    }
    panic!("run {run_id} did not finish");
}

#[tokio::test]
async fn due_automation_creates_tagged_session_and_sends_prompt() {
    let h = harness();
    let record = make(&h.state, json!({"session_ttl_seconds": 3600}));
    due(&h.state, &record, Duration::seconds(10));
    let now = Utc::now();
    tick(&h.state, now);
    let all = runs(&h.state, &record);
    assert_eq!(all.len(), 1);
    assert_eq!(all[0].trigger, "schedule");
    let session_id = SessionId::from_str(all[0].session_id.as_deref().unwrap()).unwrap();
    let session = h.state.db.get_session(&session_id).unwrap().unwrap();
    assert_eq!(session.project_id, PROJECT);
    assert_eq!(session.ttl_seconds, Some(3600));
    assert_eq!(session.automation_id.as_deref(), Some(record.id.as_str()));
    assert!(session.title.unwrap().starts_with("Nightly report · "));
    // No model is configured, so the turn fails after persisting the prompt.
    let finished = wait_finished(&h.state, &all[0].id).await;
    assert_eq!(finished.status, "failed");
    assert!(finished.finished_at.is_some());
    let messages = h.state.db.list_messages(&session_id).unwrap();
    assert!(messages.iter().any(|m| m.role == Role::User && m.content == "Summarize yesterday's commits"));
    let next = h.state.db.get_automation(&record.id).unwrap().unwrap().next_run_at.unwrap();
    assert!(next > now, "next run recomputed strictly after now");
}

#[tokio::test]
async fn overlap_skip_records_skipped_run_while_previous_is_busy() {
    let h = harness();
    let record = make(&h.state, json!({}));
    let busy = Session { status: SessionStatus::Running, ..Session::new("Code", PROJECT, None) };
    h.state.db.insert_session(&busy).unwrap();
    let mut previous = new_run(&record.id, "schedule", Utc::now(), Utc::now(), "running", None);
    previous.session_id = Some(busy.id.to_string());
    h.state.db.insert_automation_run(&previous).unwrap();
    due(&h.state, &record, Duration::seconds(5));
    tick(&h.state, Utc::now());
    let all = runs(&h.state, &record);
    let skipped = all.iter().find(|r| r.status == "skipped").expect("skipped run");
    assert!(skipped.error.as_deref().unwrap().contains("still in progress"));
    assert_eq!(h.state.db.get_automation_run(&previous.id).unwrap().unwrap().status, "running");
}

#[tokio::test]
async fn catch_up_skip_records_skip_without_session() {
    let h = harness();
    let record = make(&h.state, json!({"catch_up": "skip"}));
    due(&h.state, &record, Duration::minutes(30));
    tick(&h.state, Utc::now());
    let all = runs(&h.state, &record);
    assert_eq!(all.len(), 1);
    assert_eq!((all[0].trigger.as_str(), all[0].status.as_str()), ("catch_up", "skipped"));
    assert!(all[0].session_id.is_none());
    assert!(h.state.db.get_automation(&record.id).unwrap().unwrap().next_run_at.unwrap() > Utc::now());
}

#[tokio::test]
async fn catch_up_run_once_fires_one_catch_up_run() {
    let h = harness();
    let record = make(&h.state, json!({"catch_up": "run_once"}));
    due(&h.state, &record, Duration::hours(5));
    tick(&h.state, Utc::now());
    let all = runs(&h.state, &record);
    assert_eq!(all.len(), 1);
    assert_eq!(all[0].trigger, "catch_up");
    assert!(all[0].session_id.is_some());
    wait_finished(&h.state, &all[0].id).await;
}

#[tokio::test]
async fn once_schedule_disables_after_firing_and_disabled_never_fire() {
    let h = harness();
    let at = (Utc::now() + Duration::hours(1)).to_rfc3339();
    let once = make(&h.state, json!({"schedule": {"type": "once", "at": at}}));
    due(&h.state, &once, Duration::seconds(1));
    let disabled = make(&h.state, json!({"enabled": false}));
    h.state.db.set_automation_next_run(&disabled.id, Some(Utc::now() - Duration::seconds(5)), false).unwrap();
    tick(&h.state, Utc::now());
    let after = h.state.db.get_automation(&once.id).unwrap().unwrap();
    assert!(!after.enabled);
    assert_eq!(after.next_run_at, None);
    assert_eq!(runs(&h.state, &once).len(), 1);
    assert!(runs(&h.state, &disabled).is_empty());
    wait_finished(&h.state, &runs(&h.state, &once)[0].id).await;
}

#[tokio::test]
async fn reconcile_finishes_orphaned_runs_from_session_status() {
    let h = harness();
    let record = make(&h.state, json!({}));
    let session = Session { status: SessionStatus::Idle, ..Session::new("Code", PROJECT, None) };
    h.state.db.insert_session(&session).unwrap();
    for (role, content) in [(Role::User, "go"), (Role::Assistant, "done")] {
        h.state.db.insert_message(&Message {
            id: MessageId::new(), session_id: session.id, role, content: content.into(),
            tool_calls: vec![], tool_results: vec![], thinking: None, token_usage: None, created_at: Utc::now(),
        }).unwrap();
    }
    let mut finished = new_run(&record.id, "schedule", Utc::now(), Utc::now(), "running", None);
    finished.session_id = Some(session.id.to_string());
    h.state.db.insert_automation_run(&finished).unwrap();
    let orphan = new_run(&record.id, "schedule", Utc::now(), Utc::now(), "running", None);
    h.state.db.insert_automation_run(&orphan).unwrap();
    reconcile(&h.state);
    assert_eq!(h.state.db.get_automation_run(&finished.id).unwrap().unwrap().status, "succeeded");
    let orphan = h.state.db.get_automation_run(&orphan.id).unwrap().unwrap();
    assert_eq!(orphan.status, "failed");
    assert!(orphan.error.unwrap().contains("interrupted"));
}

#[tokio::test]
async fn manual_run_now_and_events() {
    let h = harness();
    let mut events = h.state.event_bus.subscribe();
    let record = make(&h.state, json!({"enabled": false}));
    let run = run_now(&h.state, &record.id, Utc::now()).unwrap();
    assert_eq!((run.trigger.as_str(), run.status.as_str()), ("manual", "running"));
    assert!(run.session_id.is_some());
    assert_eq!(run_now(&h.state, "missing", Utc::now()).unwrap_err().code(), "not_found");
    let mut saw_update = false;
    let mut saw_run = false;
    while let Ok(event) = events.try_recv() {
        match event {
            SystemEvent::AutomationUpdated { .. } => saw_update = true,
            SystemEvent::AutomationRun { .. } => saw_run = true,
            _ => {}
        }
    }
    assert!(saw_update && saw_run);
    wait_finished(&h.state, &run.id).await;
}
