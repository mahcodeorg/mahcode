use chrono::Utc;
use serde_json::{Value, json};

use super::*;
use crate::automation_test_support::{PROJECT, harness, input};

fn hourly() -> Value {
    json!({"type": "cron", "expr": "0 * * * *", "timezone": "UTC"})
}

fn create_with(state: &AppState, extra: Value) -> Result<AutomationRecord> {
    let mut map = input(hourly());
    for (k, v) in extra.as_object().unwrap() {
        map.insert(k.clone(), v.clone());
    }
    create(state, parse_patch(&map, true, &[])?, Utc::now())
}

#[test]
fn create_sets_defaults_next_run_and_view_shape() {
    let h = harness();
    let record = create_with(&h.state, json!({})).unwrap();
    assert!(record.enabled);
    assert_eq!((record.overlap.as_str(), record.catch_up.as_str()), ("skip", "skip"));
    assert!(record.next_run_at.unwrap() > Utc::now());
    let view = view(&h.state, &record);
    for key in ["id", "name", "project_id", "project_name", "prompt", "schedule", "schedule_description",
        "enabled", "model", "agent", "session_ttl_seconds", "overlap", "catch_up", "next_run_at",
        "last_run", "created_at", "updated_at"] {
        assert!(view.get(key).is_some(), "missing {key}");
    }
    assert_eq!(view["project_name"], "auto");
    assert_eq!(view["schedule_description"], "Every hour (UTC)");
    assert_eq!(view["last_run"], Value::Null);
}

#[test]
fn validation_errors_are_typed() {
    let h = harness();
    let s = &h.state;
    let code = |extra: Value| create_with(s, extra).unwrap_err().code();
    assert_eq!(code(json!({"name": ""})), "invalid_input");
    assert_eq!(code(json!({"name": "x".repeat(81)})), "invalid_input");
    assert_eq!(code(json!({"prompt": "  "})), "invalid_input");
    assert_eq!(code(json!({"project_id": "nope"})), "invalid_input");
    assert_eq!(code(json!({"session_ttl_seconds": 10})), "invalid_input");
    assert_eq!(code(json!({"overlap": "queue"})), "invalid_input");
    assert_eq!(code(json!({"catch_up": "all"})), "invalid_input");
    assert_eq!(code(json!({"model": "nope/model"})), "invalid_input");
    assert_eq!(code(json!({"ttl_seconds": 600})), "invalid_input", "strict unknown keys");
    assert_eq!(code(json!({"schedule": {"type": "interval", "every_seconds": 60}})), "invalid_schedule");
    assert_eq!(code(json!({"schedule": {"type": "once", "at": "2020-01-01T00:00:00Z"}})), "invalid_schedule");
    let missing = create(s, parse_patch(&json!({"name": "x"}).as_object().unwrap().clone(), true, &[]).unwrap(), Utc::now());
    assert_eq!(missing.unwrap_err().code(), "invalid_schedule");
}

#[test]
fn ttl_accepts_range_and_patch_null_clears() {
    let h = harness();
    let record = create_with(&h.state, json!({"session_ttl_seconds": 7_776_000})).unwrap();
    assert_eq!(record.session_ttl_seconds, Some(7_776_000));
    let patch = parse_patch(json!({"session_ttl_seconds": null}).as_object().unwrap(), false, &[]).unwrap();
    let updated = update(&h.state, &record.id, patch, Utc::now()).unwrap();
    assert_eq!(updated.session_ttl_seconds, None);
    assert_eq!(updated.name, record.name, "untouched fields kept");
}

#[test]
fn disable_clears_next_run_and_enable_recomputes() {
    let h = harness();
    let record = create_with(&h.state, json!({})).unwrap();
    let off = update(&h.state, &record.id, parse_patch(json!({"enabled": false}).as_object().unwrap(), false, &[]).unwrap(), Utc::now()).unwrap();
    assert_eq!(off.next_run_at, None);
    let on = update(&h.state, &record.id, parse_patch(json!({"enabled": true}).as_object().unwrap(), false, &[]).unwrap(), Utc::now()).unwrap();
    assert!(on.next_run_at.is_some());
    let missing = update(&h.state, "nope", AutomationPatch::default(), Utc::now()).unwrap_err();
    assert_eq!(missing.code(), "not_found");
}

#[test]
fn preview_reports_validity_without_writes() {
    let h = harness();
    let ok = preview(Some(&hourly()), Utc::now());
    assert_eq!(ok["valid"], true);
    assert_eq!(ok["next_runs"].as_array().unwrap().len(), 5);
    let bad = preview(Some(&json!({"type": "interval", "every_seconds": 10})), Utc::now());
    assert_eq!(bad["valid"], false);
    assert!(bad["error"].as_str().unwrap().contains("at least 300"));
    assert_eq!(bad["next_runs"], json!([]));
    assert!(h.state.db.list_automations(Some(PROJECT)).unwrap().is_empty());
}
