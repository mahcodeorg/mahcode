use chrono::{Local, TimeZone};
use serde_json::{Value, json};

use super::schedule::{
    BuilderState, ScheduleMode, cron_to_days, days_to_cron, readable_description, schedule_detail,
};
use super::zoned;
use crate::model::overview::types::Schedule;

fn now() -> chrono::DateTime<Local> {
    Local.with_ymd_and_hms(2026, 12, 29, 12, 0, 0).unwrap()
}

fn fresh() -> BuilderState {
    BuilderState::new("Europe/Helsinki", now())
}

fn cron(expr: &str, timezone: &str) -> Schedule {
    Schedule {
        kind: "cron".into(),
        expr: expr.into(),
        timezone: timezone.into(),
        ..Schedule::default()
    }
}

fn read(schedule: &Schedule) -> BuilderState {
    BuilderState::from_schedule(schedule, "Europe/Helsinki", now())
}

#[test]
fn a_new_schedule_starts_in_the_local_zone_tomorrow_morning() {
    let mut state = fresh();
    assert_eq!(
        state.build().unwrap(),
        json!({"type": "cron", "expr": "0 9 * * 1-5", "timezone": "Europe/Helsinki"})
    );
    state.mode = ScheduleMode::Once;
    assert_eq!(state.once_at, "2026-12-30T09:00");
    assert_eq!(
        state.build().unwrap(),
        json!({"type": "once", "at": "2026-12-30T07:00:00.000Z"})
    );
}

#[test]
fn one_time_runs_follow_summer_time() {
    for (wall, utc) in [
        ("2027-01-15T09:00", "2027-01-15T07:00:00.000Z"),
        ("2027-07-15T09:00", "2027-07-15T06:00:00.000Z"),
        // The clock jumps from 03:00 to 04:00 that night; the web lands here too.
        ("2027-03-28T03:30", "2027-03-28T01:30:00.000Z"),
        ("2027-03-28T04:30", "2027-03-28T01:30:00.000Z"),
    ] {
        let at = zoned::wall_to_utc(wall, "Europe/Helsinki").unwrap();
        assert_eq!(zoned::iso(at), utc, "{wall}");
    }
    assert_eq!(
        zoned::utc_to_wall("2027-07-15T06:00:00Z", "Europe/Helsinki"),
        "2027-07-15T09:00"
    );
}

#[test]
fn cron_opens_in_the_mode_the_web_picks() {
    for (expr, mode) in [
        ("0 9 * * 1-5", ScheduleMode::Daily),
        ("30 9,17 * * *", ScheduleMode::Daily),
        ("15 8 * * 3", ScheduleMode::Weekly),
        ("0 9 31 * *", ScheduleMode::Monthly),
        ("*/30 9-16 * * 1-5", ScheduleMode::Interval),
        ("0 9-17/2 * * *", ScheduleMode::Interval),
        ("0 */6 * * 1,3", ScheduleMode::Interval),
        ("*/15 * * * *", ScheduleMode::Cron),
        ("0 9 1 1 *", ScheduleMode::Cron),
        ("0 9 * * MON", ScheduleMode::Cron),
        ("0 9 13 * 5", ScheduleMode::Cron),
    ] {
        let state = read(&cron(expr, "Europe/Paris"));
        assert_eq!(state.mode, mode, "{expr}");
        assert_eq!(state.timezone, "Europe/Paris");
        // Whatever the mode, building gives the same runs back.
        assert_eq!(state.build().unwrap()["expr"], json!(expr), "{expr}");
    }
}

#[test]
fn bounds_and_anchor_survive_an_edit() {
    let mut schedule = cron("0 9 * * 1-5", "Europe/Helsinki");
    schedule.active_from = Some("2027-01-09T22:00:00.000Z".into());
    schedule.active_until = Some("2027-01-20T22:00:00.000Z".into());
    let built = read(&schedule).build().unwrap();
    assert_eq!(built["active_from"], "2027-01-09T22:00:00.000Z");
    assert_eq!(built["active_until"], "2027-01-20T22:00:00.000Z");

    let interval = Schedule {
        kind: "interval".into(),
        every_seconds: 5400,
        start_at: Some("2027-01-01T00:00:00Z".into()),
        ..Schedule::default()
    };
    assert_eq!(
        read(&interval).build().unwrap(),
        json!({"type": "interval", "every_seconds": 5400, "start_at": "2027-01-01T00:00:00Z"})
    );
}

#[test]
fn validation_uses_the_webs_words() {
    let error = |change: fn(&mut BuilderState)| {
        let mut state = fresh();
        change(&mut state);
        state.build().unwrap_err()
    };
    assert_eq!(
        error(|s| s.times = vec!["09:00".into(), "17:30".into()]),
        "All times must share the same minutes (e.g. 09:00 and 17:00)"
    );
    assert_eq!(error(|s| s.days = [false; 7]), "Pick at least one day");
    assert_eq!(
        error(|s| s.timezone = "Mars/Base".into()),
        "Unknown time zone"
    );
    assert_eq!(
        error(|s| {
            s.mode = ScheduleMode::Interval;
            s.every = "4".into();
        }),
        "The shortest interval is 5 minutes"
    );
}

#[test]
fn interval_with_active_hours_becomes_cron() {
    let mut state = fresh();
    state.mode = ScheduleMode::Interval;
    state.window_enabled = true;
    let built = state.build().unwrap();
    assert_eq!(built["expr"], Value::from("*/30 9-16 * * *"));
    assert_eq!(
        state.window_summary().unwrap(),
        "First run 09:00, last run 16:30 — 16 runs a day; nothing starts at 17:00"
    );
}

#[test]
fn day_sets_round_trip() {
    for field in ["*", "1-5", "0,6", "1,3,5"] {
        assert_eq!(days_to_cron(&cron_to_days(field).unwrap()), field);
    }
    assert_eq!(days_to_cron(&cron_to_days("7").unwrap()), "0");
    assert!(cron_to_days("MON").is_none());
}

#[test]
fn cards_show_no_raw_timestamps() {
    let date = |_: &str| "30 Dec, 09:00".to_owned();
    assert_eq!(
        readable_description("Once at 2026-12-30T07:00:00.000Z.", date),
        "Once at 30 Dec, 09:00."
    );
    let once = Schedule {
        kind: "once".into(),
        at: Some("2026-12-30T07:00:00Z".into()),
        ..Schedule::default()
    };
    assert_eq!(schedule_detail(&once, date), "at 30 Dec, 09:00");
}
