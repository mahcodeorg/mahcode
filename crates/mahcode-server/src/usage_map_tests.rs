use crate::antigravity_quota::{QuotaBucket, QuotaGroup, QuotaSnapshot};
use crate::usage_overview::{UsageHeadline, UsageProviderId, UsageStatus};

use super::{is_configured, map_window, provider_usage, sanitize_message};

fn make_bucket(window: &str, remaining_fraction: f64) -> QuotaBucket {
    QuotaBucket {
        bucket_id: window.to_string(),
        display_name: format!("{window} limit"),
        description: None,
        window: window.to_string(),
        remaining_fraction,
        reset_time: Some("2026-12-23T06:00:00Z".to_string()),
        multiplier: None,
    }
}

fn ok_snapshot(groups: Vec<QuotaGroup>) -> QuotaSnapshot {
    QuotaSnapshot {
        available: true,
        groups,
        fetched_at: Some("2026-12-23T01:50:00Z".to_string()),
        stale: false,
        error: None,
        notes: Vec::new(),
    }
}

#[test]
fn maps_ok_snapshot_and_picks_headline() {
    let snap = ok_snapshot(vec![QuotaGroup {
        display_name: "System default".to_string(),
        description: None,
        buckets: vec![
            make_bucket("five_hour", 0.58),
            make_bucket("weekly", 0.82),
        ],
    }]);

    let usage = provider_usage(UsageProviderId::Claude, &snap, true, None);
    assert_eq!(usage.id, UsageProviderId::Claude);
    assert_eq!(usage.label, "Claude");
    assert_eq!(usage.plan, None);
    assert_eq!(usage.status, UsageStatus::Ok);
    assert_eq!(usage.message, None);
    assert!(usage.can_refresh);
    assert_eq!(usage.groups.len(), 1);
    assert_eq!(usage.groups[0].windows.len(), 2);
    assert_eq!(usage.groups[0].windows[0].id, "5h");
    assert_eq!(usage.groups[0].windows[0].label, "5h");
    assert!((usage.groups[0].windows[0].used_fraction - 0.42).abs() < 1e-9);
    assert_eq!(usage.groups[0].windows[1].id, "weekly");
    assert_eq!(usage.groups[0].windows[1].label, "Weekly");
    assert_eq!(
        usage.headline,
        Some(UsageHeadline {
            group: "System default".to_string(),
            window_id: "5h".to_string(),
        })
    );
}

#[test]
fn clamps_and_skips_nan_and_infinite_remaining_fractions() {
    let snap = ok_snapshot(vec![QuotaGroup {
        display_name: "All models".to_string(),
        description: None,
        buckets: vec![
            make_bucket("5h", f64::NAN),
            make_bucket("daily", f64::INFINITY),
            make_bucket("weekly", -0.25),
            make_bucket("monthly", 1.5),
        ],
    }]);

    let usage = provider_usage(UsageProviderId::Codex, &snap, true, Some("plus".to_string()));
    assert_eq!(usage.plan.as_deref(), Some("Plus"));
    let windows = &usage.groups[0].windows;
    assert_eq!(windows.len(), 2);
    assert_eq!(windows[0].id, "weekly");
    assert_eq!(windows[0].used_fraction, 1.0);
    assert_eq!(windows[1].id, "monthly");
    assert_eq!(windows[1].used_fraction, 0.0);
}

#[test]
fn maps_window_ids_and_labels() {
    assert_eq!(map_window("5h"), ("5h".to_string(), "5h".to_string()));
    assert_eq!(map_window("five_hour"), ("5h".to_string(), "5h".to_string()));
    assert_eq!(map_window("rolling"), ("5h".to_string(), "5h".to_string()));
    assert_eq!(map_window("daily"), ("daily".to_string(), "Daily".to_string()));
    assert_eq!(map_window("weekly"), ("weekly".to_string(), "Weekly".to_string()));
    assert_eq!(map_window("seven_day"), ("weekly".to_string(), "Weekly".to_string()));
    assert_eq!(map_window("monthly"), ("monthly".to_string(), "Monthly".to_string()));
    assert_eq!(map_window("90m"), ("90m".to_string(), "90m".to_string()));
}

#[test]
fn maps_not_configured_status_and_disables_refresh() {
    let snap = QuotaSnapshot::unavailable();
    let usage = provider_usage(UsageProviderId::OpenCodeGo, &snap, false, Some("go".to_string()));
    assert_eq!(usage.status, UsageStatus::NotConfigured);
    assert!(!usage.can_refresh);
    assert_eq!(usage.plan, None);
    assert!(usage.groups.is_empty());
    assert_eq!(usage.headline, None);
    assert_eq!(usage.fetched_at, None);
    assert_eq!(usage.message.as_deref(), Some("Provider is not configured."));
}

#[test]
fn detects_all_auth_error_forms_per_provider() {
    let claude_errors = [
        "Claude Code is not signed in with a subscription",
        "Claude OAuth token expired; run `claude` to refresh",
        "Claude OAuth token missing",
        "usage endpoint returned HTTP 401",
        "usage endpoint returned HTTP 403",
    ];
    for err in claude_errors {
        let snap = QuotaSnapshot::unavailable_with_error(err.to_string());
        assert!(is_configured(UsageProviderId::Claude, &snap), "{err}");
        let usage = provider_usage(UsageProviderId::Claude, &snap, true, None);
        assert_eq!(usage.status, UsageStatus::SignInRequired, "{err}");
        assert!(usage.can_refresh);
    }

    let codex_snap = QuotaSnapshot::unavailable_with_error("HTTP 401 unauthorized".to_string());
    let codex_usage = provider_usage(UsageProviderId::Codex, &codex_snap, true, None);
    assert_eq!(codex_usage.status, UsageStatus::SignInRequired);

    let agy_snap = QuotaSnapshot::unavailable_with_error("HTTP 401: invalid token".to_string());
    let agy_usage = provider_usage(UsageProviderId::Antigravity, &agy_snap, true, None);
    assert_eq!(agy_usage.status, UsageStatus::SignInRequired);

    let oc_snap = QuotaSnapshot::unavailable_with_error("usage endpoint returned HTTP 401".to_string());
    let oc_usage = provider_usage(UsageProviderId::OpenCodeGo, &oc_snap, true, None);
    assert_eq!(oc_usage.status, UsageStatus::SignInRequired);
}

#[test]
fn auth_error_does_not_false_positive_on_ports_pids_or_paths() {
    for benign in [
        "transport error: connect 127.0.0.1:4013 refused",
        "no Antigravity language_server process found (pid 1401)",
        "failed to read /Users/me/sign in/credentials.json",
    ] {
        for id in [
            UsageProviderId::Claude,
            UsageProviderId::Codex,
            UsageProviderId::Antigravity,
            UsageProviderId::OpenCodeGo,
        ] {
            assert!(!super::is_auth_error(id, benign), "{id:?}: {benign}");
        }
    }
}

#[test]
fn maps_stale_with_data_and_failed_without_data() {
    let mut stale_with_err = ok_snapshot(vec![QuotaGroup {
        display_name: "System default".to_string(),
        description: None,
        buckets: vec![make_bucket("5h", 0.28)],
    }]);
    stale_with_err.stale = true;
    stale_with_err.error = Some("transport error: timed out".to_string());

    let stale_usage = provider_usage(UsageProviderId::Claude, &stale_with_err, true, None);
    assert_eq!(stale_usage.status, UsageStatus::Stale);
    assert_eq!(stale_usage.message.as_deref(), Some("transport error: timed out"));
    assert_eq!(stale_usage.groups.len(), 1);
    assert!(stale_usage.headline.is_some());

    let mut stale_no_err = ok_snapshot(vec![QuotaGroup {
        display_name: "System default".to_string(),
        description: None,
        buckets: vec![make_bucket("5h", 0.5)],
    }]);
    stale_no_err.stale = true;
    let stale_no_err_usage = provider_usage(UsageProviderId::Antigravity, &stale_no_err, true, None);
    assert_eq!(stale_no_err_usage.status, UsageStatus::Stale);
    assert_eq!(stale_no_err_usage.message.as_deref(), Some("Showing cached usage."));

    let failed_snap = QuotaSnapshot::unavailable_with_error("usage endpoint returned HTTP 503".to_string());
    let failed_usage = provider_usage(UsageProviderId::OpenCodeGo, &failed_snap, true, None);
    assert_eq!(failed_usage.status, UsageStatus::RefreshFailed);
    assert_eq!(failed_usage.plan.as_deref(), Some("Go"));
    assert!(failed_usage.groups.is_empty());
    assert_eq!(failed_usage.headline, None);
    assert!(failed_usage.can_refresh);
}

#[test]
fn sanitizes_bearer_tokens_and_long_http_bodies() {
    let with_bearer = sanitize_message("HTTP 401: Authorization: Bearer sk-ant-secret-token-12345");
    assert_eq!(with_bearer.as_deref(), Some("HTTP 401: Authorization"));

    let bare_bearer = sanitize_message("Bearer secret-token");
    assert_eq!(bare_bearer, None);

    let long_body = "x".repeat(250);
    let sanitized = sanitize_message(&long_body).expect("truncated");
    assert_eq!(sanitized.chars().count(), 200);
    assert!(sanitized.ends_with("..."));
}

#[test]
fn is_configured_respects_provider_signals() {
    assert!(!is_configured(
        UsageProviderId::Claude,
        &QuotaSnapshot::unavailable_with_error("no Claude Code credentials found".to_string()),
    ));
    assert!(!is_configured(
        UsageProviderId::Codex,
        &QuotaSnapshot::unavailable(),
    ));
    assert!(!is_configured(
        UsageProviderId::Antigravity,
        &QuotaSnapshot::unavailable_with_error(
            "no Antigravity language_server process found (agy missing)".to_string()
        ),
    ));
    assert!(!is_configured(
        UsageProviderId::OpenCodeGo,
        &QuotaSnapshot::unavailable_with_error("no OpenCode Go provider configured".to_string()),
    ));
}

#[test]
fn formats_opencode_go_plan_labels() {
    let snap = ok_snapshot(vec![]);
    for (raw, expected) in [
        ("go", "Go"),
        ("go-plus", "Go Plus"),
        ("go-teams", "Go Teams"),
    ] {
        let usage = provider_usage(
            UsageProviderId::OpenCodeGo,
            &snap,
            true,
            Some(raw.to_string()),
        );
        assert_eq!(usage.plan.as_deref(), Some(expected), "{raw}");
    }
}
