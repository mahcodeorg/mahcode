use serde_json::json;

use super::schedule::{BuilderState, IntervalUnit, ScheduleMode, parse_time, schedule_detail};
use crate::model::overview::types::Schedule;

#[test]
fn interval_validates_bounds() {
    let mut b = BuilderState {
        mode: ScheduleMode::Interval,
        every: "2".into(),
        unit: IntervalUnit::Minutes,
        ..BuilderState::default()
    };
    assert!(b.build().is_err());

    b.every = "15".into();
    assert_eq!(
        b.build().unwrap(),
        json!({ "type": "interval", "every_seconds": 900 })
    );

    b.every = "40".into();
    b.unit = IntervalUnit::Days;
    assert!(b.build().is_err());
}

#[test]
fn daily_weekly_monthly_and_cron_build() {
    let b = BuilderState {
        mode: ScheduleMode::Daily,
        time: "08:30".into(),
        days: [false, true, true, true, true, true, false],
        timezone: "Europe/Helsinki".into(),
        ..BuilderState::default()
    };
    assert_eq!(
        b.build().unwrap(),
        json!({ "type": "cron", "expr": "30 8 * * 1,2,3,4,5", "timezone": "Europe/Helsinki" })
    );

    let weekly = BuilderState {
        mode: ScheduleMode::Weekly,
        time: "10:00".into(),
        weekday: 3,
        ..BuilderState::default()
    };
    assert_eq!(
        weekly.build().unwrap(),
        json!({ "type": "cron", "expr": "0 10 * * 3", "timezone": "UTC" })
    );

    let monthly = BuilderState {
        mode: ScheduleMode::Monthly,
        time: "07:15".into(),
        month_day: "15".into(),
        ..BuilderState::default()
    };
    assert_eq!(
        monthly.build().unwrap(),
        json!({ "type": "cron", "expr": "15 7 15 * *", "timezone": "UTC" })
    );

    let bad_cron = BuilderState {
        mode: ScheduleMode::Cron,
        cron_expr: "0 9 *".into(),
        ..BuilderState::default()
    };
    assert!(bad_cron.build().is_err());
}

#[test]
fn parse_time_rejects_bad_values() {
    assert_eq!(parse_time("09:05"), Ok((9, 5)));
    assert!(parse_time("24:00").is_err());
    assert!(parse_time("12:60").is_err());
    assert!(parse_time("noon").is_err());
}

#[test]
fn detail_formats_all_kinds() {
    let cron = Schedule {
        kind: "cron".into(),
        expr: "0 9 * * 1-5".into(),
        timezone: "UTC".into(),
        ..Default::default()
    };
    assert_eq!(schedule_detail(&cron), "0 9 * * 1-5 · UTC");

    let iv = Schedule {
        kind: "interval".into(),
        every_seconds: 7200,
        ..Default::default()
    };
    assert_eq!(schedule_detail(&iv), "every 2h");

    let once = Schedule {
        kind: "once".into(),
        at: Some("2026-05-01T09:00:00Z".into()),
        ..Default::default()
    };
    assert_eq!(schedule_detail(&once), "at 2026-05-01T09:00:00Z");
}
