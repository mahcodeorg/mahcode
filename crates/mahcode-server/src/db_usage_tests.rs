use chrono::{DateTime, TimeDelta, Utc};

use crate::db::Database;
use crate::usage_overview::{
    ProviderUsage, UsageGroup, UsageHeadline, UsageProviderId, UsageStatus, UsageWindow,
};

fn utc(raw: &str) -> DateTime<Utc> {
    DateTime::parse_from_rfc3339(raw)
        .unwrap()
        .with_timezone(&Utc)
}

fn sample_usage(
    id: UsageProviderId,
    status: UsageStatus,
    groups: Vec<(&str, Vec<(&str, f64)>)>,
    headline: Option<(&str, &str)>,
) -> ProviderUsage {
    ProviderUsage {
        id,
        label: id.as_str().to_string(),
        plan: None,
        status,
        message: None,
        fetched_at: Some("2026-12-23T01:00:00Z".to_string()),
        can_refresh: true,
        groups: groups
            .into_iter()
            .map(|(label, windows)| UsageGroup {
                label: label.to_string(),
                windows: windows
                    .into_iter()
                    .map(|(wid, used)| UsageWindow {
                        id: wid.to_string(),
                        label: wid.to_string(),
                        used_fraction: used,
                        resets_at: Some("2026-12-23T06:00:00Z".to_string()),
                        multiplier: None,
                    })
                    .collect(),
            })
            .collect(),
        headline: headline.map(|(g, w)| UsageHeadline {
            group: g.to_string(),
            window_id: w.to_string(),
        }),
    }
}

#[test]
fn dedupes_same_fraction_within_five_minutes() {
    let db = Database::open_in_memory().unwrap();
    let t0 = utc("2026-12-23T01:00:00Z");

    let u1 = sample_usage(
        UsageProviderId::Claude,
        UsageStatus::Ok,
        vec![("System default", vec![("5h", 0.42)])],
        None,
    );
    assert_eq!(db.record_usage_samples(&u1, t0).unwrap(), 1);

    // Same fraction within 5 min (< 0.0005 diff) -> skipped.
    let u2 = sample_usage(
        UsageProviderId::Claude,
        UsageStatus::Ok,
        vec![("System default", vec![("5h", 0.4202)])],
        None,
    );
    assert_eq!(
        db.record_usage_samples(&u2, t0 + TimeDelta::minutes(4))
            .unwrap(),
        0
    );

    // Different fraction within 5 min -> recorded.
    let u3 = sample_usage(
        UsageProviderId::Claude,
        UsageStatus::Stale,
        vec![("System default", vec![("5h", 0.50)])],
        None,
    );
    assert_eq!(
        db.record_usage_samples(&u3, t0 + TimeDelta::minutes(4))
            .unwrap(),
        1
    );

    // Same fraction at >= 5 min -> recorded.
    assert_eq!(
        db.record_usage_samples(&u3, t0 + TimeDelta::minutes(9))
            .unwrap(),
        1
    );

    // Non-ok/non-stale statuses are not recorded.
    let failed = sample_usage(
        UsageProviderId::Claude,
        UsageStatus::RefreshFailed,
        vec![("System default", vec![("5h", 0.90)])],
        None,
    );
    assert_eq!(
        db.record_usage_samples(&failed, t0 + TimeDelta::minutes(10))
            .unwrap(),
        0
    );

    let pts = db
        .usage_history(
            UsageProviderId::Claude,
            "5h",
            t0 - TimeDelta::minutes(1),
            None,
        )
        .unwrap();
    assert_eq!(pts.len(), 3);
    assert_eq!(pts[0].t, "2026-12-23T01:00:00Z");
    assert_eq!(pts[1].t, "2026-12-23T01:04:00Z");
    assert_eq!(pts[2].t, "2026-12-23T01:09:00Z");
}

#[test]
fn history_filters_since_and_picks_headline_or_first_group() {
    let db = Database::open_in_memory().unwrap();
    let t0 = utc("2026-12-20T00:00:00Z");
    let t1 = utc("2026-12-22T00:00:00Z");

    let u0 = sample_usage(
        UsageProviderId::Antigravity,
        UsageStatus::Ok,
        vec![("Claude/GPT", vec![("5h", 0.80)]), ("Gemini", vec![("5h", 0.20)])],
        Some(("Claude/GPT", "5h")),
    );
    let u1 = sample_usage(
        UsageProviderId::Antigravity,
        UsageStatus::Ok,
        vec![("Claude/GPT", vec![("5h", 0.85)]), ("Gemini", vec![("5h", 0.25)])],
        Some(("Claude/GPT", "5h")),
    );
    db.record_usage_samples(&u0, t0).unwrap();
    db.record_usage_samples(&u1, t1).unwrap();

    // Without headline_group, picks first group ("Claude/GPT").
    let first_grp = db
        .usage_history(
            UsageProviderId::Antigravity,
            "5h",
            utc("2026-12-21T00:00:00Z"),
            None,
        )
        .unwrap();
    assert_eq!(first_grp.len(), 1);
    assert!((first_grp[0].used_fraction - 0.85).abs() < 1e-9);

    // With headline_group = "Gemini", picks Gemini across full range.
    let gemini = db
        .usage_history(
            UsageProviderId::Antigravity,
            "5h",
            utc("2026-12-19T00:00:00Z"),
            Some("Gemini"),
        )
        .unwrap();
    assert_eq!(gemini.len(), 2);
    assert!((gemini[0].used_fraction - 0.20).abs() < 1e-9);
    assert!((gemini[1].used_fraction - 0.25).abs() < 1e-9);
}

#[test]
fn prune_deletes_samples_older_than_cutoff() {
    let db = Database::open_in_memory().unwrap();
    let old = utc("2026-11-01T00:00:00Z");
    let recent = utc("2026-12-22T00:00:00Z");

    let u = sample_usage(
        UsageProviderId::Codex,
        UsageStatus::Ok,
        vec![("System default", vec![("weekly", 0.30)])],
        None,
    );
    db.record_usage_samples(&u, old).unwrap();
    db.record_usage_samples(&u, recent).unwrap();

    let deleted = db
        .prune_usage_samples(utc("2026-11-23T00:00:00Z"))
        .unwrap();
    assert_eq!(deleted, 1);

    let remaining = db
        .usage_history(
            UsageProviderId::Codex,
            "weekly",
            utc("2026-10-01T00:00:00Z"),
            None,
        )
        .unwrap();
    assert_eq!(remaining.len(), 1);
    assert_eq!(remaining[0].t, "2026-12-22T00:00:00Z");
}
