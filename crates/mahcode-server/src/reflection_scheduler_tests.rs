use chrono::{DateTime, FixedOffset, Utc};

use crate::memory_settings::ReflectionSettings;
use crate::reflection_scheduler::{ScheduleDecision, evaluate_schedule};

fn utc(s: &str) -> DateTime<Utc> {
    DateTime::parse_from_rfc3339(s).unwrap().with_timezone(&Utc)
}

fn enabled_settings(run_at: &str) -> ReflectionSettings {
    ReflectionSettings {
        enabled: true,
        model: Some("anthropic/claude-sonnet-4".to_string()),
        run_at: run_at.to_string(),
        ..ReflectionSettings::default()
    }
}

#[test]
fn disabled_or_missing_model_returns_disabled() {
    let offset = FixedOffset::east_opt(0).unwrap();
    let now = utc("2026-06-01T03:05:00Z");

    let mut s = enabled_settings("03:00");
    s.enabled = false;
    assert_eq!(
        evaluate_schedule(&s, now, offset, None, None),
        ScheduleDecision::Disabled
    );

    s.enabled = true;
    s.model = None;
    assert_eq!(
        evaluate_schedule(&s, now, offset, None, None),
        ScheduleDecision::Disabled
    );

    s.model = Some("   ".to_string());
    assert_eq!(
        evaluate_schedule(&s, now, offset, None, None),
        ScheduleDecision::Disabled
    );
}

#[test]
fn before_slot_sleeps_until_todays_slot() {
    let offset = FixedOffset::east_opt(2 * 3600).unwrap();
    let s = enabled_settings("03:00");
    // 02:55+02:00 == 00:55Z (yesterday's 03:00+02:00 was ~24h ago, >6h)
    let now = utc("2026-06-01T00:55:00Z");
    let expected = utc("2026-06-01T01:00:00Z");
    assert_eq!(
        evaluate_schedule(&s, now, offset, None, None),
        ScheduleDecision::SleepUntil {
            next_slot: expected
        }
    );
}

#[test]
fn after_slot_within_window_fires_once() {
    let offset = FixedOffset::east_opt(2 * 3600).unwrap();
    let s = enabled_settings("03:00");
    let slot = utc("2026-06-01T01:00:00Z");
    let now = utc("2026-06-01T01:05:00Z");

    assert_eq!(
        evaluate_schedule(&s, now, offset, None, None),
        ScheduleDecision::RunDue { slot }
    );
}

#[test]
fn same_slot_dedupes_via_memory_and_persisted_run() {
    let offset = FixedOffset::east_opt(0).unwrap();
    let s = enabled_settings("03:00");
    let slot = utc("2026-06-01T03:00:00Z");
    let now = utc("2026-06-01T03:10:00Z");
    let tomorrow = utc("2026-06-02T03:00:00Z");

    assert_eq!(
        evaluate_schedule(&s, now, offset, Some(slot), None),
        ScheduleDecision::SleepUntil {
            next_slot: tomorrow
        }
    );
    assert_eq!(
        evaluate_schedule(&s, now, offset, None, Some(utc("2026-06-01T03:00:05Z"))),
        ScheduleDecision::SleepUntil {
            next_slot: tomorrow
        }
    );
}

#[test]
fn more_than_six_hours_late_skips_to_next_slot() {
    let offset = FixedOffset::east_opt(0).unwrap();
    let s = enabled_settings("03:00");
    // Exactly 6h00m01s late -> skip to tomorrow
    let now = utc("2026-06-01T09:00:01Z");
    let tomorrow = utc("2026-06-02T03:00:00Z");
    assert_eq!(
        evaluate_schedule(&s, now, offset, None, None),
        ScheduleDecision::SleepUntil {
            next_slot: tomorrow
        }
    );

    // Exactly 6h00m00s late -> still within window
    let on_edge = utc("2026-06-01T09:00:00Z");
    assert_eq!(
        evaluate_schedule(&s, on_edge, offset, None, None),
        ScheduleDecision::RunDue {
            slot: utc("2026-06-01T03:00:00Z")
        }
    );
}

#[test]
fn cross_midnight_and_negative_offset_dst_safe() {
    // UTC-5: 23:00 local on May 31 == 2026-06-01T04:00:00Z
    let offset = FixedOffset::west_opt(5 * 3600).unwrap();
    let s = enabled_settings("23:00");

    // At 01:00 local on June 1 (06:00Z), 2h after yesterday's 23:00 local slot -> due
    let now_within = utc("2026-06-01T06:00:00Z");
    assert_eq!(
        evaluate_schedule(&s, now_within, offset, None, None),
        ScheduleDecision::RunDue {
            slot: utc("2026-06-01T04:00:00Z")
        }
    );

    // At 05:01 local on June 1 (10:01Z), 6h01m after yesterday's slot -> skip to tonight's 23:00
    let now_late = utc("2026-06-01T10:01:00Z");
    assert_eq!(
        evaluate_schedule(&s, now_late, offset, None, None),
        ScheduleDecision::SleepUntil {
            next_slot: utc("2026-06-02T04:00:00Z")
        }
    );
}
