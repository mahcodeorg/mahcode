//! Unit tests for proactive bot quota-reset reminders (`bot_quota_resume`).

use chrono::{DateTime, Duration, Utc};
use mahcode_core::{Session, SessionId, SessionStatus};

use super::{
    compute_quota_resume_at, evaluate_bot_with_usage, find_5h_window, is_duplicate_reminder,
    model_to_provider, reminder_label, reminder_name,
};
use crate::automation_schedule::Schedule;
use crate::automation_test_support::{PROJECT, harness};
use crate::db_bots::BotRecord;
use crate::usage_overview::{
    ProviderUsage, UsageGroup, UsageHeadline, UsageProviderId, UsageStatus, UsageWindow,
};

fn ts(raw: &str) -> DateTime<Utc> {
    DateTime::parse_from_rfc3339(raw)
        .expect("valid RFC3339")
        .with_timezone(&Utc)
}

fn make_usage(
    provider: UsageProviderId,
    groups: Vec<UsageGroup>,
    headline: Option<UsageHeadline>,
) -> ProviderUsage {
    ProviderUsage {
        id: provider,
        label: provider.as_str().to_string(),
        plan: None,
        status: UsageStatus::Ok,
        message: None,
        fetched_at: None,
        can_refresh: true,
        groups,
        headline,
    }
}

fn single_5h_usage(
    provider: UsageProviderId,
    used_fraction: f64,
    resets_at: &str,
) -> ProviderUsage {
    let group = UsageGroup {
        label: "All models".to_string(),
        windows: vec![UsageWindow {
            id: "5h".to_string(),
            label: "5h".to_string(),
            used_fraction,
            resets_at: Some(resets_at.to_string()),
            multiplier: None,
        }],
    };
    make_usage(
        provider,
        vec![group],
        Some(UsageHeadline {
            group: "All models".to_string(),
            window_id: "5h".to_string(),
        }),
    )
}

fn seed_session(
    state: &crate::AppState,
    project_id: &str,
    parent_session_id: Option<SessionId>,
    model: Option<&str>,
    status: SessionStatus,
) -> SessionId {
    let id = SessionId::new();
    let now = Utc::now();
    state
        .db
        .insert_session(&Session {
            id,
            project_id: project_id.to_string(),
            parent_session_id,
            agent: "Code".to_string(),
            title: None,
            status,
            messages: Vec::new(),
            created_at: now,
            updated_at: now,
        })
        .expect("insert session");
    if let Some(m) = model {
        state
            .db
            .update_session_selected_model(&id, Some(m))
            .expect("set session model");
    }
    id
}

fn seed_bot(
    state: &crate::AppState,
    project_id: &str,
    model: Option<&str>,
    status: SessionStatus,
    quota_resume_enabled: bool,
) -> BotRecord {
    let session_id = seed_session(state, project_id, None, model, status);
    let now = Utc::now().timestamp_millis();
    let bot = BotRecord {
        id: uuid::Uuid::new_v4().to_string(),
        project_id: project_id.to_string(),
        session_id,
        name: "Release Bot".to_string(),
        description: String::new(),
        icon: "bot".to_string(),
        color: "purple".to_string(),
        instructions: String::new(),
        compactor_model: None,
        compactor_prompt: None,
        auto_compact_tokens: Some(300_000),
        auto_compact_on_idle: false,
        keep_recent_turns: 3,
        context_enabled: false,
        quota_resume_enabled,
        kind: Default::default(),
        permissions: None,
        folder_created: false,
        created_at: now,
        updated_at: now,
    };
    state.db.insert_bot(&bot).expect("insert bot");
    bot
}

#[test]
fn compute_quota_resume_at_rounds_up_with_buffer() {
    let now = ts("2026-06-01T01:00:00Z");

    // Past or equal returns None.
    assert_eq!(compute_quota_resume_at(now, now), None);
    assert_eq!(
        compute_quota_resume_at(ts("2026-06-01T00:59:59Z"), now),
        None
    );

    // 01:27:00 + 2m = 01:29:00 -> 01:30:00
    assert_eq!(
        compute_quota_resume_at(ts("2026-06-01T01:27:00Z"), now),
        Some(ts("2026-06-01T01:30:00Z"))
    );
    // 01:25:00 + 2m = 01:27:00 -> 01:30:00
    assert_eq!(
        compute_quota_resume_at(ts("2026-06-01T01:25:00Z"), now),
        Some(ts("2026-06-01T01:30:00Z"))
    );
    // 01:28:01 + 2m = 01:30:01 -> 01:35:00
    assert_eq!(
        compute_quota_resume_at(ts("2026-06-01T01:28:01Z"), now),
        Some(ts("2026-06-01T01:35:00Z"))
    );
    // Exact boundary after buffer stays on boundary: 01:28:00 + 2m = 01:30:00
    assert_eq!(
        compute_quota_resume_at(ts("2026-06-01T01:28:00Z"), now),
        Some(ts("2026-06-01T01:30:00Z"))
    );
}

#[test]
fn model_to_provider_maps_cli_models_and_ignores_api_models() {
    assert_eq!(
        model_to_provider(Some("claude-code/opus-4"), None),
        Some(UsageProviderId::Claude)
    );
    assert_eq!(
        model_to_provider(Some("codex/gpt-5"), None),
        Some(UsageProviderId::Codex)
    );
    assert_eq!(
        model_to_provider(Some("antigravity/gemini-2.5-pro"), None),
        Some(UsageProviderId::Antigravity)
    );
    assert_eq!(
        model_to_provider(Some("opencode-go/glm-5"), None),
        Some(UsageProviderId::OpenCodeGo)
    );
    // Direct API models must be ignored even if last_engine was a CLI engine.
    assert_eq!(
        model_to_provider(Some("wirellm/smart"), Some("claude")),
        None
    );
    assert_eq!(model_to_provider(Some("openai/gpt-4.1"), None), None);
    // Fallback to last_engine when model is absent.
    assert_eq!(
        model_to_provider(None, Some("claude")),
        Some(UsageProviderId::Claude)
    );
    assert_eq!(
        model_to_provider(None, Some("codex")),
        Some(UsageProviderId::Codex)
    );
    assert_eq!(
        model_to_provider(None, Some("antigravity")),
        Some(UsageProviderId::Antigravity)
    );
}

#[test]
fn find_5h_window_matches_model_group_and_falls_back_to_headline() {
    let usage = make_usage(
        UsageProviderId::Antigravity,
        vec![
            UsageGroup {
                label: "Gemini".to_string(),
                windows: vec![UsageWindow {
                    id: "5h".to_string(),
                    label: "5h".to_string(),
                    used_fraction: 0.40,
                    resets_at: Some("2026-06-01T03:00:00Z".to_string()),
                    multiplier: None,
                }],
            },
            UsageGroup {
                label: "Claude".to_string(),
                windows: vec![UsageWindow {
                    id: "5h".to_string(),
                    label: "5h".to_string(),
                    used_fraction: 0.95,
                    resets_at: Some("2026-06-01T02:27:00Z".to_string()),
                    multiplier: None,
                }],
            },
        ],
        Some(UsageHeadline {
            group: "Claude".to_string(),
            window_id: "5h".to_string(),
        }),
    );

    let (g1, _) = find_5h_window(&usage, Some("antigravity/gemini-2.5-pro")).unwrap();
    assert_eq!(g1.label, "Gemini");

    let (g2, _) = find_5h_window(&usage, Some("antigravity/claude-sonnet-4")).unwrap();
    assert_eq!(g2.label, "Claude");

    // No match falls back to headline group.
    let (g3, _) = find_5h_window(&usage, Some("antigravity/unknown-model")).unwrap();
    assert_eq!(g3.label, "Claude");
}

#[test]
fn disabled_bot_and_all_idle_bot_are_noops() {
    let h = harness();
    let state = &h.state;
    let now = ts("2026-06-01T01:00:00Z");
    let usage = single_5h_usage(UsageProviderId::Claude, 0.95, "2026-06-01T01:27:00Z");

    // Disabled bot running at 95% -> no-op.
    let disabled = seed_bot(
        state,
        PROJECT,
        Some("claude-code/sonnet-4"),
        SessionStatus::Running,
        false,
    );
    let created = evaluate_bot_with_usage(state, &disabled, |_| Some(usage.clone()), None, now);
    assert!(created.is_empty());

    // Enabled bot with everything idle -> no-op.
    let idle = seed_bot(
        state,
        PROJECT,
        Some("claude-code/sonnet-4"),
        SessionStatus::Idle,
        true,
    );
    let created = evaluate_bot_with_usage(state, &idle, |_| Some(usage.clone()), None, now);
    assert!(created.is_empty());
}

#[test]
fn below_threshold_is_noop_and_at_or_above_schedules_once_with_dedup() {
    let h = harness();
    let state = &h.state;
    let now = ts("2026-06-01T01:00:00Z");
    let bot = seed_bot(
        state,
        PROJECT,
        Some("claude-code/opus-4"),
        SessionStatus::Running,
        true,
    );

    // 89% -> no-op.
    let low = single_5h_usage(UsageProviderId::Claude, 0.89, "2026-06-01T01:27:00Z");
    assert!(evaluate_bot_with_usage(state, &bot, |_| Some(low.clone()), None, now).is_empty());

    // 90% -> creates one-shot automation at 01:30:00Z.
    let high = single_5h_usage(UsageProviderId::Claude, 0.90, "2026-06-01T01:27:00Z");
    let created = evaluate_bot_with_usage(state, &bot, |_| Some(high.clone()), None, now);
    assert_eq!(created.len(), 1);
    let rec = &created[0];
    assert_eq!(rec.target_bot_id.as_deref(), Some(bot.id.as_str()));
    assert_eq!(rec.catch_up, "run_once");
    assert_eq!(rec.overlap, "skip");
    assert!(rec.enabled);
    let expected_name = reminder_name(&reminder_label(UsageProviderId::Claude, false, "All models"));
    assert_eq!(rec.name, expected_name);
    let sched: Schedule = serde_json::from_str(&rec.schedule_json).unwrap();
    assert_eq!(
        sched,
        Schedule::Once {
            at: "2026-06-01T01:30:00Z".to_string()
        }
    );

    // Repeated evaluation with slightly drifted reset time (within ±15m) deduplicates.
    let drifted = single_5h_usage(UsageProviderId::Claude, 0.94, "2026-06-01T01:36:00Z");
    assert!(evaluate_bot_with_usage(state, &bot, |_| Some(drifted.clone()), None, now).is_empty());
    assert_eq!(state.db.list_automations_for_bot(&bot.id).unwrap().len(), 1);

    // Direct helper check beyond ±15m is not a duplicate.
    let existing = state.db.list_automations_for_bot(&bot.id).unwrap();
    assert!(is_duplicate_reminder(
        &existing,
        &expected_name,
        ts("2026-06-01T01:45:00Z")
    ));
    assert!(!is_duplicate_reminder(
        &existing,
        &expected_name,
        ts("2026-06-01T01:45:00Z") + Duration::minutes(1)
    ));
}

#[test]
fn idle_bot_waiting_on_running_or_faulted_child_or_nested_subagent_triggers() {
    let h = harness();
    let state = &h.state;
    let now = ts("2026-06-01T01:00:00Z");
    let bot = seed_bot(
        state,
        PROJECT,
        Some("wirellm/smart"),
        SessionStatus::Idle,
        true,
    );

    // Managed session owned by the bot (idle itself).
    let managed_id = seed_session(state, PROJECT, None, None, SessionStatus::Idle);
    state
        .db
        .set_session_owner(&managed_id, Some(&bot.session_id))
        .expect("set owner");

    // Nested subagent under the managed session that is Faulted on Codex.
    let _subagent_id = seed_session(
        state,
        PROJECT,
        Some(managed_id),
        Some("codex/gpt-5"),
        SessionStatus::Faulted,
    );

    let codex_usage = single_5h_usage(UsageProviderId::Codex, 0.96, "2026-06-01T01:28:01Z");
    let created = evaluate_bot_with_usage(
        state,
        &bot,
        |id| (id == UsageProviderId::Codex).then(|| codex_usage.clone()),
        None,
        now,
    );
    assert_eq!(created.len(), 1);
    assert_eq!(created[0].name, "Quota reset follow-up (Codex)");
    let sched: Schedule = serde_json::from_str(&created[0].schedule_json).unwrap();
    assert_eq!(
        sched,
        Schedule::Once {
            at: "2026-06-01T01:35:00Z".to_string()
        }
    );
}

#[test]
fn removed_reminder_is_not_scheduled_again_for_the_same_reset() {
    let h = harness();
    let state = &h.state;
    let now = ts("2026-06-01T01:00:00Z");
    let bot = seed_bot(state, PROJECT, Some("claude-code/opus-4"), SessionStatus::Running, true);
    let usage = single_5h_usage(UsageProviderId::Claude, 0.95, "2026-06-01T01:27:00Z");
    let created = evaluate_bot_with_usage(state, &bot, |_| Some(usage.clone()), None, now);

    // It fires at 01:30 and is removed once run; the cached usage is still the
    // old snapshot, whose reset is now in the past.
    state.db.delete_automation(&created[0].id).unwrap();
    let fired = ts("2026-06-01T01:30:00Z");
    assert!(evaluate_bot_with_usage(state, &bot, |_| Some(usage.clone()), None, fired).is_empty());
    assert!(state.db.list_automations_for_bot(&bot.id).unwrap().is_empty());
}
