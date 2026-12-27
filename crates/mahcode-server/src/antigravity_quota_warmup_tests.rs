use std::collections::{HashMap, HashSet};
#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;

use chrono::{TimeZone, Utc};

use crate::antigravity_quota::{QuotaBucket, QuotaGroup, QuotaSnapshot};
use crate::antigravity_quota_warmup::{
    CATCHUP_WINDOW, MAX_WARMUP_ATTEMPTS, QuotaPool, QuotaWarmupSettings, RETRY_BACKOFF,
    SchedulerState, WARMUP_PROMPT, bucket_pool, due_target, due_target_with_retries,
    load_fired_keys, load_pending_targets, merge_targets, model_pool, next_sleep,
    record_fired_key, resolve_warmup_model, warmup_args, weekly_reset_targets,
};
#[cfg(unix)]
use crate::antigravity_quota_warmup::run_warmup_with_bin;
use crate::db::Database;

fn bucket_with_id(id: &str, window: &str, reset_time: Option<&str>) -> QuotaBucket {
    QuotaBucket {
        bucket_id: id.to_string(),
        display_name: format!("{window} limit"),
        description: None,
        window: window.to_string(),
        remaining_fraction: if reset_time.is_some() { 0.5 } else { 1.0 },
        reset_time: reset_time.map(str::to_string),
        multiplier: None,
    }
}

fn bucket(window: &str, reset_time: Option<&str>) -> QuotaBucket {
    bucket_with_id(&format!("b-{window}"), window, reset_time)
}

fn snapshot(groups: Vec<(&str, Vec<QuotaBucket>)>) -> QuotaSnapshot {
    QuotaSnapshot {
        available: true,
        groups: groups
            .into_iter()
            .map(|(name, buckets)| QuotaGroup {
                display_name: name.to_string(),
                description: None,
                buckets,
            })
            .collect(),
        fetched_at: None,
        stale: false,
        error: None,
        notes: Vec::new(),
    }
}

#[test]
fn weekly_reset_targets_keeps_distinct_buckets_and_adds_one_minute() {
    let snap = snapshot(vec![
        (
            "Gemini Models",
            vec![
                bucket_with_id("gemini-weekly", "weekly", Some("2026-12-21T21:58:50Z")),
                bucket_with_id("gemini-weekly", "weekly", Some("2026-12-21T21:58:50Z")),
                bucket_with_id("gemini-5h", "5h", Some("2026-12-15T02:53:10Z")),
            ],
        ),
        (
            "Claude and GPT models",
            vec![
                bucket_with_id("3p-weekly", "weekly", Some("2026-12-21T21:58:50Z")),
                bucket_with_id("3p-weekly-empty", "weekly", None),
            ],
        ),
    ]);

    let targets = weekly_reset_targets(&snap);
    assert_eq!(
        targets.len(),
        2,
        "distinct buckets with same reset timestamp must both be tracked"
    );
    assert_eq!(targets[0].bucket_id, "3p-weekly");
    assert_eq!(targets[0].reset_key, "3p-weekly@2026-12-21T21:59:50Z");
    assert_eq!(targets[1].bucket_id, "gemini-weekly");
    assert_eq!(targets[1].reset_key, "gemini-weekly@2026-12-21T21:59:50Z");
    assert_eq!(
        targets[1].fire_at,
        Utc.with_ymd_and_hms(2026, 12, 21, 21, 59, 50).unwrap()
    );
}

#[test]
fn weekly_reset_targets_sorts_multiple_resets() {
    let snap = snapshot(vec![(
        "Group",
        vec![
            bucket_with_id("gemini-weekly", "weekly", Some("2026-12-19T10:00:00Z")),
            bucket_with_id("3p-weekly", "weekly", Some("2026-12-18T13:34:32Z")),
        ],
    )]);

    let keys: Vec<String> = weekly_reset_targets(&snap)
        .into_iter()
        .map(|t| t.reset_key)
        .collect();
    assert_eq!(
        keys,
        vec![
            "3p-weekly@2026-12-18T13:35:32Z",
            "gemini-weekly@2026-12-19T10:01:00Z",
        ]
    );
}

#[test]
fn weekly_reset_targets_ignores_unparseable_reset_times() {
    let snap = snapshot(vec![("Group", vec![bucket("weekly", Some("not-a-date"))])]);
    assert!(weekly_reset_targets(&snap).is_empty());
}

#[test]
fn merge_targets_retains_pending_target_when_reset_clears_reset_time() {
    let before = snapshot(vec![(
        "Gemini Models",
        vec![bucket_with_id(
            "gemini-weekly",
            "weekly",
            Some("2026-12-21T21:58:50Z"),
        )],
    )]);
    let initial = weekly_reset_targets(&before);
    assert_eq!(initial.len(), 1);

    // 20s after reset, 40s before fire_at: Antigravity cleared reset_time (100% remaining).
    let after_reset = snapshot(vec![(
        "Gemini Models",
        vec![bucket_with_id("gemini-weekly", "weekly", None)],
    )]);
    let now = Utc.with_ymd_and_hms(2026, 12, 21, 21, 59, 10).unwrap();
    let merged = merge_targets(&initial, &after_reset, now, &HashSet::new());
    assert_eq!(merged, initial, "pending target must survive reset_time clearing");

    // Once past the catch-up window, the expired target is pruned.
    let expired = now + CATCHUP_WINDOW + chrono::Duration::minutes(2);
    assert!(merge_targets(&initial, &after_reset, expired, &HashSet::new()).is_empty());
}

#[test]
fn merge_targets_drops_old_target_when_new_weekly_cycle_already_started() {
    let before = snapshot(vec![(
        "Gemini Models",
        vec![bucket_with_id(
            "gemini-weekly",
            "weekly",
            Some("2026-12-21T21:58:50Z"),
        )],
    )]);
    let initial = weekly_reset_targets(&before);

    // User already sent a prompt right after reset, starting next week's cycle.
    let restarted = snapshot(vec![(
        "Gemini Models",
        vec![bucket_with_id(
            "gemini-weekly",
            "weekly",
            Some("2026-12-28T21:59:00Z"),
        )],
    )]);
    let now = Utc.with_ymd_and_hms(2026, 12, 21, 21, 59, 55).unwrap();
    let merged = merge_targets(&initial, &restarted, now, &HashSet::new());
    assert_eq!(merged.len(), 1);
    assert_eq!(merged[0].reset_key, "gemini-weekly@2026-12-28T22:00:00Z");
}

#[test]
fn scheduler_persists_pending_targets_and_uses_short_retry_when_unavailable() {
    let db = Database::open_in_memory().unwrap();
    let t0 = Utc.with_ymd_and_hms(2026, 12, 21, 21, 50, 0).unwrap();

    // Cold-start failure: unavailable snapshot retries in 60s instead of 600s.
    let mut sched = SchedulerState::load(&db);
    sched.apply_snapshot(&db, &QuotaSnapshot::unavailable(), t0);
    assert!(!sched.last_snapshot_available);
    assert_eq!(
        sched.next_sleep(&db, t0),
        std::time::Duration::from_secs(60)
    );
    assert!(!sched.needs_refresh(t0 + chrono::Duration::seconds(30)));
    assert!(sched.needs_refresh(t0 + chrono::Duration::seconds(60)));

    // Healthy snapshot persists the upcoming target.
    let snap = snapshot(vec![(
        "Gemini Models",
        vec![bucket_with_id(
            "gemini-weekly",
            "weekly",
            Some("2026-12-21T21:58:50Z"),
        )],
    )]);
    sched.apply_snapshot(&db, &snap, t0 + chrono::Duration::seconds(60));
    assert_eq!(load_pending_targets(&db).len(), 1);

    // Simulate daemon restart 5 minutes after reset when API returns reset_time: None.
    let mut restarted = SchedulerState::load(&db);
    let wake_at = Utc.with_ymd_and_hms(2026, 12, 21, 22, 3, 50).unwrap();
    let cleared = snapshot(vec![(
        "Gemini Models",
        vec![bucket_with_id("gemini-weekly", "weekly", None)],
    )]);
    restarted.apply_snapshot(&db, &cleared, wake_at);
    let fired = restarted.combined_fired_keys(&db);
    let due = due_target_with_retries(&restarted.targets, wake_at, &fired, &restarted.retries)
        .expect("catch-up target survives restart + cleared reset_time");
    assert_eq!(due.reset_key, "gemini-weekly@2026-12-21T21:59:50Z");
}

#[test]
fn resolve_warmup_model_matches_quota_pools() {
    assert_eq!(bucket_pool("gemini-weekly", "Gemini Models"), QuotaPool::Gemini);
    assert_eq!(
        bucket_pool("3p-weekly", "Claude and GPT models"),
        QuotaPool::ThirdParty
    );
    assert_eq!(model_pool("antigravity/gemini-4-neon-low"), QuotaPool::Gemini);
    assert_eq!(
        model_pool("antigravity/claude-sonnet-5-5-low"),
        QuotaPool::ThirdParty
    );
    assert_eq!(model_pool("antigravity/gpt-oss-120b-medium"), QuotaPool::ThirdParty);

    let snap = snapshot(vec![
        (
            "Gemini Models",
            vec![bucket_with_id(
                "gemini-weekly",
                "weekly",
                Some("2026-12-21T21:58:50Z"),
            )],
        ),
        (
            "Claude and GPT models",
            vec![bucket_with_id(
                "3p-weekly",
                "weekly",
                Some("2026-12-18T13:34:32Z"),
            )],
        ),
    ]);
    let targets = weekly_reset_targets(&snap);
    let third_party_target = &targets[0];
    let gemini_target = &targets[1];

    let discovered = vec![
        "antigravity/default".to_string(),
        "antigravity/gemini-4-neon-high".to_string(),
        "antigravity/claude-opus-5-5-high".to_string(),
        "antigravity/claude-sonnet-5-5-high".to_string(),
        "antigravity/claude-sonnet-5-5-low".to_string(),
    ];

    // Configured Gemini model warms Gemini directly, and auto-picks cheapest 3p model for 3p reset.
    assert_eq!(
        resolve_warmup_model(
            gemini_target,
            Some("antigravity/gemini-4-neon-low"),
            &discovered,
        ),
        Some(Some("antigravity/gemini-4-neon-low".to_string()))
    );
    assert_eq!(
        resolve_warmup_model(
            third_party_target,
            Some("antigravity/gemini-4-neon-low"),
            &discovered,
        ),
        Some(Some("antigravity/claude-sonnet-5-5-low".to_string()))
    );

    // Configured Claude model warms 3p directly, and falls back to CLI default for Gemini reset.
    assert_eq!(
        resolve_warmup_model(
            third_party_target,
            Some("antigravity/claude-opus-5-5-low"),
            &discovered,
        ),
        Some(Some("antigravity/claude-opus-5-5-low".to_string()))
    );
    assert_eq!(
        resolve_warmup_model(
            gemini_target,
            Some("antigravity/claude-opus-5-5-low"),
            &discovered,
        ),
        Some(None)
    );

    // When no 3p model is discovered, 3p reset skips instead of running a Gemini default prompt.
    assert_eq!(
        resolve_warmup_model(third_party_target, None, &[]),
        None
    );
    assert_eq!(
        resolve_warmup_model(gemini_target, None, &[]),
        Some(None)
    );
}

#[test]
fn due_target_fires_only_inside_catchup_window() {
    let snap = snapshot(vec![(
        "Group",
        vec![bucket("weekly", Some("2026-12-21T21:58:50Z"))],
    )]);
    let targets = weekly_reset_targets(&snap);
    let fire_at = targets[0].fire_at;

    // One second before the delay elapses is too early.
    assert!(due_target(&targets, fire_at - chrono::Duration::seconds(1), &[]).is_none());
    // Exactly at fire time is due.
    assert!(due_target(&targets, fire_at, &[]).is_some());
    // Inside catch-up window is due.
    let inside = due_target(&targets, fire_at + chrono::Duration::minutes(10), &[]);
    assert_eq!(inside.unwrap().reset_key, targets[0].reset_key);
    // Past the catch-up window is skipped.
    assert!(due_target(&targets, fire_at + chrono::Duration::minutes(16), &[]).is_none());
}

#[test]
fn due_target_skips_already_fired_reset() {
    let snap = snapshot(vec![(
        "Group",
        vec![bucket("weekly", Some("2026-12-21T21:58:50Z"))],
    )]);
    let targets = weekly_reset_targets(&snap);
    let fire_at = targets[0].fire_at;
    let fired = vec![targets[0].reset_key.clone()];
    assert!(
        due_target(&targets, fire_at, &fired).is_none(),
        "same reset key must not fire twice"
    );
}

#[test]
fn due_target_still_fires_the_other_reset_when_two_are_due() {
    let snap = snapshot(vec![(
        "Group",
        vec![
            bucket_with_id("3p-weekly", "weekly", Some("2026-12-18T13:34:32Z")),
            bucket_with_id("gemini-weekly", "weekly", Some("2026-12-18T13:36:00Z")),
        ],
    )]);
    let targets = weekly_reset_targets(&snap);
    assert_eq!(targets.len(), 2);
    // At a time when both are due, only the fired one is skipped.
    let now = targets[1].fire_at;
    let fired = vec![targets[0].reset_key.clone()];
    let next = due_target(&targets, now, &fired).expect("second reset still fires");
    assert_eq!(next.reset_key, targets[1].reset_key);
}

#[test]
fn scheduler_retries_failures_with_backoff_and_caps_attempts() {
    let db = Database::open_in_memory().unwrap();
    let snap = snapshot(vec![(
        "Gemini Models",
        vec![bucket_with_id(
            "gemini-weekly",
            "weekly",
            Some("2026-12-21T21:58:50Z"),
        )],
    )]);
    let mut sched = SchedulerState::load(&db);
    let t0 = Utc.with_ymd_and_hms(2026, 12, 21, 21, 59, 50).unwrap();
    sched.apply_snapshot(&db, &snap, t0);
    let target = sched.targets[0].clone();

    // First MAX_WARMUP_ATTEMPTS - 1 failures schedule a retry after RETRY_BACKOFF.
    let mut now = t0;
    for attempt in 1..MAX_WARMUP_ATTEMPTS {
        let exhausted = sched.record_failure(&db, &target, now);
        assert!(!exhausted, "attempt {attempt} should retry");
        let fired = sched.combined_fired_keys(&db);
        assert!(
            due_target_with_retries(&sched.targets, now + chrono::Duration::seconds(30), &fired, &sched.retries)
                .is_none(),
            "backoff suppresses immediate retry"
        );
        assert_eq!(
            sched.next_sleep(&db, now),
            RETRY_BACKOFF.to_std().unwrap(),
            "sleep aligns with retry backoff"
        );
        now += RETRY_BACKOFF;
        assert!(
            due_target_with_retries(&sched.targets, now, &fired, &sched.retries).is_some(),
            "target becomes due again once backoff elapses"
        );
    }

    // Final failure exhausts attempts and records the reset key as fired.
    assert!(sched.record_failure(&db, &target, now));
    assert!(load_fired_keys(&db).contains(&target.reset_key));
    assert!(sched.targets.is_empty());
    let fired = sched.combined_fired_keys(&db);
    assert!(due_target_with_retries(&sched.targets, now + RETRY_BACKOFF, &fired, &HashMap::new()).is_none());
}

#[test]
fn next_sleep_clamps_to_min_intermediate_and_max() {
    let snap = snapshot(vec![(
        "Group",
        vec![bucket("weekly", Some("2026-12-21T21:58:50Z"))],
    )]);
    let targets = weekly_reset_targets(&snap);
    let fire_at = targets[0].fire_at;

    // Due now -> clamped up to MIN_SLEEP (1s).
    assert_eq!(
        next_sleep(&targets, fire_at, &[]),
        std::time::Duration::from_secs(1)
    );
    // Intermediate wait -> sleeps the exact remaining duration.
    assert_eq!(
        next_sleep(&targets, fire_at - chrono::Duration::seconds(30), &[]),
        std::time::Duration::from_secs(30)
    );
    // Far in the future -> clamped to REFRESH_INTERVAL (600s).
    let far_before = fire_at - chrono::Duration::days(3);
    assert_eq!(
        next_sleep(&targets, far_before, &[]),
        std::time::Duration::from_secs(600)
    );
    // Finished and missed -> REFRESH_INTERVAL.
    assert_eq!(
        next_sleep(&targets, fire_at + chrono::Duration::hours(1), &[]),
        std::time::Duration::from_secs(600)
    );
    // Already fired -> REFRESH_INTERVAL.
    let fired = vec![targets[0].reset_key.clone()];
    assert_eq!(
        next_sleep(&targets, fire_at - chrono::Duration::minutes(5), &fired),
        std::time::Duration::from_secs(600)
    );
}

#[test]
fn settings_default_disabled_and_roundtrip_normalizes() {
    let db = Database::open_in_memory().unwrap();
    let loaded = QuotaWarmupSettings::load(&db);
    assert!(!loaded.enabled);
    assert_eq!(loaded.model, None);

    db.set_preference(
        crate::antigravity_quota_warmup::QUOTA_WARMUP_SETTINGS_KEY,
        "{bad",
    )
    .unwrap();
    assert_eq!(QuotaWarmupSettings::load(&db), QuotaWarmupSettings::default());

    let settings = QuotaWarmupSettings {
        enabled: true,
        model: Some("  ANTIGRAVITY/gemini-4-neon-low  ".into()),
    };
    let saved = settings.save(&db).unwrap();
    assert_eq!(
        saved.model.as_deref(),
        Some("antigravity/gemini-4-neon-low")
    );
    assert_eq!(QuotaWarmupSettings::load(&db), saved);
}

#[test]
fn settings_validate_rejects_non_antigravity_and_empty_slug_models() {
    assert!(QuotaWarmupSettings::default().validate().is_ok());
    for ok in [
        "antigravity/gemini-4-neon-low",
        "agy/gemini-4-neon-low",
        "ANTIGRAVITY/gemini-4-neon-low",
        "   ",
    ] {
        assert!(
            QuotaWarmupSettings {
                enabled: true,
                model: Some(ok.into()),
            }
            .validate()
            .is_ok(),
            "expected valid model: {ok}"
        );
    }
    for bad in [
        "openai/gpt-4o",
        "claude-code/opus",
        "gemini-4-neon-low",
        "antigravity",
        "agy",
        "antigravity/",
        "agy/   ",
    ] {
        let err = QuotaWarmupSettings {
            enabled: true,
            model: Some(bad.into()),
        }
        .validate()
        .expect_err(&format!("invalid model must fail: {bad}"));
        assert!(err.to_string().contains("Antigravity"), "{err}");
    }
}

#[test]
fn warmup_args_include_prompt_and_optional_model() {
    let plain = warmup_args(None);
    assert_eq!(
        plain,
        vec![
            "--dangerously-skip-permissions".to_string(),
            "-p".to_string(),
            WARMUP_PROMPT.to_string(),
        ]
    );

    let with_model = warmup_args(Some("  ANTIGRAVITY/gemini-4-neon-low  "));
    assert_eq!(
        with_model,
        vec![
            "--dangerously-skip-permissions".to_string(),
            "--model".to_string(),
            "gemini-4-neon-low".to_string(),
            "-p".to_string(),
            WARMUP_PROMPT.to_string(),
        ]
    );
}

#[cfg(unix)]
#[tokio::test]
async fn run_warmup_with_bin_passes_prompt_and_model() {
    let dir = tempfile::tempdir().expect("tempdir");
    let args_file = dir.path().join("args.txt");
    let fake_agy = dir.path().join("agy");
    let script = format!(
        "#!/bin/sh\nprintf '%s\\n' \"$@\" > \"{}\"\nexit 0\n",
        args_file.display()
    );
    std::fs::write(&fake_agy, script).expect("write fake agy");
    std::fs::set_permissions(&fake_agy, std::fs::Permissions::from_mode(0o755)).expect("chmod");

    run_warmup_with_bin(&fake_agy, Some("antigravity/gemini-4-neon-low"))
        .await
        .expect("fake agy succeeds");

    let recorded = std::fs::read_to_string(&args_file).expect("args recorded");
    let lines: Vec<&str> = recorded.lines().collect();
    assert!(lines.contains(&"--dangerously-skip-permissions"), "{recorded}");
    assert!(lines.contains(&"--model"), "{recorded}");
    assert!(lines.contains(&"gemini-4-neon-low"), "{recorded}");
    assert!(lines.contains(&"-p"), "{recorded}");
    assert!(lines.contains(&WARMUP_PROMPT), "{recorded}");
}

#[cfg(unix)]
#[tokio::test]
async fn run_warmup_with_bin_reports_stderr_on_failure() {
    let dir = tempfile::tempdir().expect("tempdir");
    let fake_agy = dir.path().join("agy");
    std::fs::write(&fake_agy, "#!/bin/sh\necho 'auth token expired' >&2\nexit 3\n")
        .expect("write fake agy");
    std::fs::set_permissions(&fake_agy, std::fs::Permissions::from_mode(0o755)).expect("chmod");

    let err = run_warmup_with_bin(&fake_agy, None)
        .await
        .expect_err("nonzero exit fails");
    assert!(err.contains("status"), "{err}");
    assert!(err.contains("auth token expired"), "{err}");
}

#[test]
fn fired_keys_roundtrip_through_preferences_and_stay_bounded() {
    let db = Database::open_in_memory().unwrap();
    assert!(load_fired_keys(&db).is_empty());

    record_fired_key(&db, "gemini-weekly@2026-12-21T21:59:50Z").unwrap();
    record_fired_key(&db, "gemini-weekly@2026-12-21T21:59:50Z").unwrap();
    assert_eq!(
        load_fired_keys(&db),
        vec!["gemini-weekly@2026-12-21T21:59:50Z"]
    );

    for i in 0..20 {
        record_fired_key(&db, &format!("gemini-weekly@2026-01-{:02}T00:00:00Z", i + 1)).unwrap();
    }
    let keys = load_fired_keys(&db);
    assert_eq!(keys.len(), 16, "list stays bounded");
    assert_eq!(keys.last().unwrap(), "gemini-weekly@2026-01-20T00:00:00Z");
}
