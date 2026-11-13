use chrono::{DateTime, TimeZone, Utc};
use serde_json::json;

use super::*;

fn utc(raw: &str) -> DateTime<Utc> {
    DateTime::parse_from_rfc3339(raw).unwrap().with_timezone(&Utc)
}

fn compiled(value: serde_json::Value) -> CompiledSchedule {
    Schedule::from_json(&value).unwrap().compile().unwrap()
}

fn cron_hel(expr: &str) -> CompiledSchedule {
    compiled(json!({"type": "cron", "expr": expr, "timezone": "Europe/Helsinki"}))
}

#[test]
fn parses_tagged_union_and_rejects_unknown_shapes() {
    assert!(Schedule::from_json(&json!({"type": "cron", "expr": "0 9 * * *"})).is_ok());
    let err = Schedule::from_json(&json!({"type": "weekly"})).unwrap_err();
    assert!(err.contains("unknown variant"), "{err}");
    let err = Schedule::from_json(&json!({"type": "cron", "expr": "0 9 * * *", "tz": "UTC"})).unwrap_err();
    assert!(err.contains("unknown field"), "{err}");
    assert!(Schedule::from_json(&json!("0 9 * * *")).unwrap_err().contains("must be an object"));
}

#[test]
fn cron_validation_is_human_readable() {
    let six = Schedule::from_json(&json!({"type": "cron", "expr": "0 0 9 * * *"})).unwrap();
    assert!(six.compile().unwrap_err().contains("exactly 5 fields"));
    let bad = Schedule::from_json(&json!({"type": "cron", "expr": "61 * * * *"})).unwrap();
    assert!(bad.compile().unwrap_err().contains("invalid cron expr"));
    let tz = Schedule::from_json(&json!({"type": "cron", "expr": "0 9 * * *", "timezone": "Mars/Base"})).unwrap();
    assert!(tz.compile().unwrap_err().contains("unknown time zone"));
}

#[test]
fn cron_accepts_names_macros_lists_and_steps() {
    for expr in ["0 9 * * MON-FRI", "0 0 1 JAN *", "@hourly", "@daily", "@weekly", "@monthly", "@midnight", "0,30 8-18/2 * * 1,3,5"] {
        let schedule = Schedule::from_json(&json!({"type": "cron", "expr": expr, "timezone": "UTC"})).unwrap();
        assert!(schedule.compile().is_ok(), "{expr}");
    }
    let hourly = compiled(json!({"type": "cron", "expr": "@hourly", "timezone": "UTC"}));
    assert_eq!(hourly.next_after(utc("2026-05-01T10:15:00Z")), Some(utc("2026-05-01T11:00:00Z")));
}

#[test]
fn weekday_window_every_30_minutes() {
    let s = cron_hel("*/30 9-16 * * 1-5");
    // Friday 2026-05-15 16:30 Helsinki (13:30Z) is the last run of the week.
    let runs = s.next_runs(utc("2026-05-15T13:00:00Z"), 3);
    assert_eq!(runs, vec![utc("2026-05-15T13:30:00Z"), utc("2026-05-18T06:00:00Z"), utc("2026-05-18T06:30:00Z")]);
}

#[test]
fn dst_spring_forward_keeps_local_wall_time() {
    let daily = cron_hel("0 9 * * *");
    let runs = daily.next_runs(utc("2026-03-28T00:00:00Z"), 2);
    assert_eq!(runs, vec![utc("2026-03-28T07:00:00Z"), utc("2026-03-29T06:00:00Z")]);
    // 03:30 does not exist on 2026-03-29 in Helsinki: runs right after the gap (04:00 EEST).
    let gap = cron_hel("30 3 * * *");
    assert_eq!(gap.next_after(utc("2026-03-28T22:00:00Z")), Some(utc("2026-03-29T01:00:00Z")));
}

#[test]
fn dst_fall_back_runs_fixed_time_once() {
    let overlap = cron_hel("30 3 * * *");
    let runs = overlap.next_runs(utc("2026-10-24T22:00:00Z"), 2);
    assert_eq!(runs, vec![utc("2026-10-25T00:30:00Z"), utc("2026-10-26T01:30:00Z")]);
}

#[test]
fn interval_minimum_and_epoch_alignment() {
    let short = Schedule::from_json(&json!({"type": "interval", "every_seconds": 299})).unwrap();
    assert!(short.compile().unwrap_err().contains("at least 300"));
    let hourly = compiled(json!({"type": "interval", "every_seconds": 3600}));
    assert_eq!(hourly.next_after(utc("2026-05-01T10:15:00Z")), Some(utc("2026-05-01T11:00:00Z")));
    assert_eq!(hourly.next_after(utc("2026-05-01T11:00:00Z")), Some(utc("2026-05-01T12:00:00Z")));
}

#[test]
fn interval_anchors_on_start_at() {
    let s = compiled(json!({"type": "interval", "every_seconds": 900, "start_at": "2026-05-01T10:05:00Z"}));
    assert_eq!(s.next_after(utc("2026-04-01T00:00:00Z")), Some(utc("2026-05-01T10:05:00Z")));
    assert_eq!(s.next_after(utc("2026-05-01T10:05:00Z")), Some(utc("2026-05-01T10:20:00Z")));
}

#[test]
fn once_fires_once_and_past_is_rejected() {
    let s = compiled(json!({"type": "once", "at": "2026-12-01T09:00:00+02:00"}));
    assert_eq!(s.next_after(utc("2026-11-01T00:00:00Z")), Some(utc("2026-12-01T07:00:00Z")));
    assert_eq!(s.next_after(utc("2026-12-01T07:00:00Z")), None);
    let past = Schedule::from_json(&json!({"type": "once", "at": "2020-01-01T00:00:00Z"})).unwrap();
    assert!(past.validate_new(Utc::now()).unwrap_err().contains("in the past"));
    let naive = Schedule::from_json(&json!({"type": "once", "at": "2026-12-01T09:00:00"})).unwrap();
    assert!(naive.compile().unwrap_err().contains("UTC offset"));
}

#[test]
fn active_window_bounds_runs() {
    let s = compiled(json!({"type": "cron", "expr": "0 12 * * *", "timezone": "UTC",
        "active_from": "2026-06-10", "active_until": "2026-06-11"}));
    let runs = s.next_runs(utc("2026-01-01T00:00:00Z"), 5);
    assert_eq!(runs, vec![utc("2026-06-10T12:00:00Z"), utc("2026-06-11T12:00:00Z")]);
    let i = compiled(json!({"type": "interval", "every_seconds": 3600,
        "active_from": "2026-06-10T10:00:00Z", "active_until": "2026-06-10T12:00:00Z"}));
    assert_eq!(i.next_runs(utc("2026-01-01T00:00:00Z"), 5).len(), 3);
    let reversed = Schedule::from_json(&json!({"type": "cron", "expr": "0 12 * * *",
        "active_from": "2026-06-12", "active_until": "2026-06-11"})).unwrap();
    assert!(reversed.compile().unwrap_err().contains("before active_until"));
    let expired = Schedule::from_json(&json!({"type": "cron", "expr": "0 12 * * *", "active_until": "2020-01-01"})).unwrap();
    assert!(expired.validate_new(Utc::now()).unwrap_err().contains("no future runs"));
}

#[test]
fn normalization_fills_default_timezone() {
    let s = Schedule::from_json(&json!({"type": "cron", "expr": " 0 9 * * * "})).unwrap().normalized();
    let Schedule::Cron { expr, timezone, .. } = s else { panic!("cron") };
    assert_eq!(expr, "0 9 * * *");
    assert_eq!(timezone, Some(local_timezone()));
}

#[test]
fn describe_common_patterns() {
    assert_eq!(cron_hel("*/30 9-16 * * 1-5").describe(), "Every 30 minutes, 09:00–16:30, Monday to Friday (Europe/Helsinki)");
    assert_eq!(cron_hel("0 9 * * *").describe(), "At 09:00, every day (Europe/Helsinki)");
    assert_eq!(cron_hel("0 8 * * MON").describe(), "At 08:00, every Monday (Europe/Helsinki)");
    assert_eq!(cron_hel("@hourly").describe(), "Every hour (Europe/Helsinki)");
    assert_eq!(cron_hel("*/15 * * * *").describe(), "Every 15 minutes (Europe/Helsinki)");
    assert_eq!(cron_hel("0 9,17 * * 1,3,5").describe(), "At 09:00 and 17:00, on Monday, Wednesday and Friday (Europe/Helsinki)");
    assert_eq!(cron_hel("0 6 1 * *").describe(), "At 06:00, on day 1 of every month (Europe/Helsinki)");
    // Unusual shapes fall back to croner's generic English.
    assert!(!cron_hel("0 8 * * MON#1").describe().is_empty());
    assert_eq!(compiled(json!({"type": "interval", "every_seconds": 1800})).describe(), "Every 30 minutes");
    assert_eq!(compiled(json!({"type": "interval", "every_seconds": 5400})).describe(), "Every 1 hour 30 minutes");
    let once_at = DateTime::parse_from_rfc3339("2026-11-13T19:14:00Z").unwrap();
    let helsinki: chrono_tz::Tz = "Europe/Helsinki".parse().unwrap();
    assert_eq!(crate::automation_describe::describe_once(&once_at, helsinki), "Once on 2026-11-13 at 21:14 (Europe/Helsinki)");
    assert_eq!(crate::automation_describe::describe_once(&once_at, chrono_tz::Tz::UTC), "Once on 2026-11-13 at 19:14 (UTC)");
    // `describe()` uses the daemon's local zone, whatever the submitted offset.
    let once = compiled(json!({"type": "once", "at": "2026-12-01T09:00:00+02:00"})).describe();
    assert!(once.starts_with("Once on 2026-12-0") && once.ends_with(&format!("({})", local_timezone())), "{once}");
    let windowed = compiled(json!({"type": "cron", "expr": "0 9 * * *", "timezone": "UTC", "active_until": "2026-12-31"}));
    assert_eq!(windowed.describe(), "At 09:00, every day (UTC), until 2026-12-31");
    let _ = Utc.with_ymd_and_hms(2026, 1, 1, 0, 0, 0);
}

#[test]
fn croner_extensions_documented_in_guides_compile() {
    for expr in ["0 18 L * *", "0 8 * * MON#1", "0 9 * * 5L"] {
        let s = compiled(json!({"type": "cron", "expr": expr, "timezone": "UTC"}));
        assert!(s.next_after(utc("2026-01-01T00:00:00Z")).is_some(), "{expr}");
    }
    let first_monday = compiled(json!({"type": "cron", "expr": "0 8 * * MON#1", "timezone": "UTC"}));
    assert_eq!(first_monday.next_after(utc("2026-12-01T00:00:00Z")), Some(utc("2026-12-07T08:00:00Z")));
}
