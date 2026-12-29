use chrono::{DateTime, Duration, Utc};

use super::quota::{Level, Provider, keep_last_good, row};
use super::text::*;
use super::types::{Bucket, McpServer, Model, Quota, Schedule, UtilityModels};

fn now() -> DateTime<Utc> {
    parse_time("2026-03-10T12:00:00Z").unwrap()
}

#[test]
fn counts_and_ages_read_as_on_the_web() {
    assert_eq!(token_count(950), "950");
    assert_eq!(token_count(26_400), "26k");
    assert_eq!(token_count(1_250_000), "1.2M");
    assert_eq!(plural(1, "tool"), "1 tool");
    assert_eq!(plural(2, "tool"), "2 tools");
    let now = now();
    assert_eq!(ago(now - Duration::seconds(20), now), "just now");
    assert_eq!(ago(now - Duration::minutes(5), now), "5m ago");
    assert_eq!(ago(now - Duration::hours(3), now), "3h ago");
    assert_eq!(ago(now - Duration::days(2), now), "2d ago");
    assert_eq!(cache_age(now - Duration::minutes(90), now), "1h ago");
}

#[test]
fn time_left_drops_the_parts_that_are_zero() {
    let now = now();
    let left = |minutes| duration_left(now + Duration::minutes(minutes), now);
    assert_eq!(left(12), "12m");
    assert_eq!(left(98), "1h 38m");
    assert_eq!(left(120), "2h");
    assert_eq!(left(5 * 1440 + 17 * 60), "5d 17h");
    assert_eq!(left(0), "now");
    assert_eq!(duration_left(now + Duration::seconds(30), now), "<1m");
}

#[test]
fn a_schedule_is_named_by_its_kind() {
    let cron = Schedule {
        kind: "cron".into(),
        expr: "0 9 * * 1-5".into(),
        timezone: "Europe/London".into(),
        ..Schedule::default()
    };
    assert_eq!(schedule_detail(&cron), "0 9 * * 1-5 · Europe/London");
    let every = |seconds| {
        schedule_detail(&Schedule {
            kind: "interval".into(),
            every_seconds: seconds,
            ..Schedule::default()
        })
    };
    assert_eq!(every(172_800), "every 2d");
    assert_eq!(every(7200), "every 2h");
    assert_eq!(every(900), "every 15m");
    assert!(!schedule_words("Once at 2026-03-11T08:00:00Z.").contains("2026-03-11T"));
}

#[test]
fn mcp_status_words_become_states() {
    let state = |status: &str| {
        mcp_state(&McpServer {
            status: status.into(),
            ..McpServer::default()
        })
    };
    assert_eq!(
        state("Connected (discovered 3 tools)"),
        (McpKind::Connected, "3 tools".into())
    );
    assert_eq!(state("not started").0, McpKind::Idle);
    assert_eq!(state("Blocked: untrusted project").0, McpKind::Blocked);
    assert_eq!(state("disabled").0, McpKind::Disabled);
    assert_eq!(state("connecting").0, McpKind::Connecting);
    assert_eq!(state("spawn error: no such file").0, McpKind::Failed);
}

#[test]
fn a_model_is_called_by_its_name() {
    let models = [Model {
        id: "claude-code/sonnet".into(),
        name: "Claude Code · Sonnet".into(),
    }];
    assert_eq!(
        model_name("claude-code/sonnet#medium", &models),
        "Claude Code · Sonnet"
    );
    assert_eq!(model_name("example/other", &models), "other");
    let saved = UtilityModels::default();
    assert_eq!(
        utility_line("general", Some(&saved), &models),
        "General utility model (your default model)"
    );
    assert_eq!(
        utility_line("private", Some(&saved), &models),
        "Private utility model (not set)"
    );
}

#[test]
fn a_quota_row_warns_as_it_fills() {
    let bucket = |remaining| Bucket {
        window: "weekly".into(),
        remaining_fraction: remaining,
        reset_time: Some("2026-03-12T12:00:00Z".into()),
        ..Bucket::default()
    };
    let full = row(&bucket(0.08), now());
    assert_eq!(full.label, "Weekly");
    assert_eq!(full.percent, "92% used");
    assert_eq!(full.level, Level::Low);
    assert_eq!(full.reset_in.as_deref(), Some("2d"));
    assert_eq!(row(&bucket(0.3), now()).level, Level::Warn);
    assert_eq!(row(&bucket(0.9), now()).level, Level::Good);
}

#[test]
fn only_known_providers_have_a_quota() {
    assert_eq!(
        Provider::of("claude-code/sonnet#high"),
        Some(Provider::Claude)
    );
    assert_eq!(Provider::of("codex/large"), Some(Provider::Codex));
    assert_eq!(Provider::of("example/model"), None);
}

#[test]
fn an_empty_answer_does_not_hide_a_meter() {
    let old = Quota {
        available: true,
        ..Quota::default()
    };
    let kept = keep_last_good(Some(&old), Quota::default());
    assert!(kept.available && kept.stale);
    assert!(!keep_last_good(None, Quota::default()).available);
}
