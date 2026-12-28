use chrono::{DateTime, TimeZone, Utc};
use mahcode_core::{MessageId, Session, SessionId, SessionStatus};

use super::*;
use crate::automation_test_support::{PROJECT, harness};
use crate::db::Database;
use crate::db_bots::BotRecord;
use crate::db_held_messages::HeldMessage;
use crate::routes_bots::build_bot_view;
use crate::usage_overview::{
    ProviderUsage, UsageGroup, UsageHeadline, UsageProviderId, UsageStatus, UsageWindow,
};

fn utc(y: i32, mo: u32, d: u32, h: u32, m: u32, s: u32) -> DateTime<Utc> {
    Utc.with_ymd_and_hms(y, mo, d, h, m, s).single().unwrap()
}

fn mock_usage(provider: UsageProviderId, used_fraction: f64, resets_at: Option<&str>) -> ProviderUsage {
    ProviderUsage {
        id: provider,
        label: provider_display_label(provider).to_string(),
        plan: None,
        status: UsageStatus::Ok,
        message: None,
        fetched_at: None,
        can_refresh: true,
        groups: vec![UsageGroup {
            label: "All models".to_string(),
            windows: vec![UsageWindow {
                id: "5h".to_string(),
                label: "5h window".to_string(),
                used_fraction,
                resets_at: resets_at.map(str::to_string),
                multiplier: None,
            }],
        }],
        headline: Some(UsageHeadline {
            group: "All models".to_string(),
            window_id: "5h".to_string(),
        }),
    }
}

fn seed_session(
    state: &AppState,
    project_id: &str,
    parent_session_id: Option<SessionId>,
    model: Option<&str>,
    status: SessionStatus,
) -> SessionId {
    let mut session = Session::new("Code", project_id.to_string(), parent_session_id);
    session.status = status;
    let id = state.db.insert_session(&session).unwrap();
    if let Some(m) = model {
        state.db.update_session_selected_model(&id, Some(m)).unwrap();
    }
    id
}

fn seed_bot(state: &AppState, project_id: &str, session_id: SessionId) -> BotRecord {
    let now = Utc::now().timestamp_millis();
    let bot = BotRecord {
        id: uuid::Uuid::new_v4().to_string(),
        project_id: project_id.to_string(),
        session_id,
        name: "Worker Bot".to_string(),
        description: String::new(),
        icon: "bot".to_string(),
        color: "purple".to_string(),
        instructions: String::new(),
        compactor_model: None,
        compactor_prompt: None,
        auto_compact_tokens: Some(300_000),
        auto_compact_on_idle: false,
        keep_recent_turns: 4,
        context_enabled: false,
        quota_resume_enabled: true,
        kind: Default::default(),
        permissions: None,
        folder_created: false,
        created_at: now,
        updated_at: now,
    };
    state.db.insert_bot(&bot).unwrap();
    bot
}

#[test]
fn detects_claude_quota_refusals() {
    assert!(detect_quota_refusal(
        ExternalEngineKind::ClaudeCode,
        "You've hit your 5-hour limit · resets 5:20pm (Europe/Helsinki)"
    )
    .is_some());
    assert!(detect_quota_refusal(
        ExternalEngineKind::ClaudeCode,
        "You have hit your weekly limit."
    )
    .is_some());
    assert!(detect_quota_refusal(
        ExternalEngineKind::ClaudeCode,
        "API Error: rate_limit_error"
    )
    .is_some());
    assert!(detect_quota_refusal(
        ExternalEngineKind::ClaudeCode,
        "You've hit your extra usage limit for this month"
    )
    .is_some());
    assert!(detect_quota_refusal(
        ExternalEngineKind::ClaudeCode,
        "Sure! Here is the Rust implementation you asked for."
    )
    .is_none());
}

#[test]
fn detects_antigravity_and_codex_quota_refusals() {
    assert!(detect_quota_refusal(
        ExternalEngineKind::Antigravity,
        "Individual quota reached for this model."
    )
    .is_some());
    assert!(detect_quota_refusal(
        ExternalEngineKind::Antigravity,
        "RESOURCE_EXHAUSTED: please retry later"
    )
    .is_some());
    assert!(detect_quota_refusal(
        ExternalEngineKind::Antigravity,
        "AGY_ERROR: HTTP 429 quota exceeded"
    )
    .is_some());
    assert!(detect_quota_refusal(
        ExternalEngineKind::Codex,
        "> codex: You've hit your usage limit"
    )
    .is_some());
    assert!(detect_quota_refusal(
        ExternalEngineKind::Codex,
        "Error: 429 Too Many Requests"
    )
    .is_some());
}

#[test]
fn detects_fatal_quota_lines() {
    assert!(detect_fatal_quota_line(r#"{"type":"turn.failed","error":"usage limit exceeded"}"#).is_some());
    assert!(detect_fatal_quota_line("[error] HTTP 429 rate limit").is_some());
    assert!(detect_fatal_quota_line("normal stdout message").is_none());
}

#[test]
fn extracts_relative_and_timezone_clock_resets() {
    let now = utc(2026, 5, 10, 12, 0, 0);

    let rel = extract_reset_at_from_text("Limit reached, resets in 1h 14m", now).unwrap();
    assert_eq!(rel, utc(2026, 5, 10, 13, 14, 0));

    // Europe/Helsinki is UTC+3 in May, so 5:20pm local = 14:20 UTC (same day).
    let hel = extract_reset_at_from_text(
        "You've hit your 5-hour limit · resets 5:20pm (Europe/Helsinki)",
        now,
    )
    .unwrap();
    assert_eq!(hel, utc(2026, 5, 10, 14, 20, 0));

    // When local clock time already passed today, roll to tomorrow.
    let past_utc = extract_reset_at_from_text("resets 11:00 (UTC)", now).unwrap();
    assert_eq!(past_utc, utc(2026, 5, 11, 11, 0, 0));
}

#[test]
fn build_info_prefers_cached_reset_and_round_trips_marker() {
    let now = utc(2026, 5, 10, 12, 0, 0);
    let usage = mock_usage(UsageProviderId::Claude, 1.0, Some("2026-05-10T14:11:00Z"));
    let info = build_quota_block_info(
        UsageProviderId::Claude,
        "You've hit your 5-hour limit · resets 5:20pm (Europe/Helsinki)".to_string(),
        Some(&usage),
        Some("claude-code/sonnet"),
        now,
        Some(utc(2026, 5, 10, 14, 15, 0)),
    );
    assert_eq!(info.provider, "claude");
    assert_eq!(info.provider_label, "Claude");
    assert_eq!(info.window_label.as_deref(), Some("5h"));
    assert_eq!(info.resets_at.as_deref(), Some("2026-05-10T14:11:00Z"));
    assert_eq!(info.resume_at.as_deref(), Some("2026-05-10T14:15:00Z"));
    assert!(info.auto_resume_scheduled);
    assert_eq!(info.auto_resume_at.as_deref(), Some("2026-05-10T14:15:00Z"));

    let marker = format_quota_limit_marker(&info);
    let (prefix, json) = marker.split_once('\n').unwrap();
    assert_eq!(prefix, QUOTA_LIMIT_MARKER);
    let parsed: QuotaBlockInfo = serde_json::from_str(json).unwrap();
    assert_eq!(parsed, info);
}

#[test]
fn different_provider_detection() {
    assert!(!is_different_provider(Some("claude-code/sonnet"), Some("claude_code"), Some("claude-code/opus")));
    assert!(is_different_provider(Some("claude-code/sonnet"), Some("claude_code"), Some("codex/gpt-5")));
    assert!(is_different_provider(None, Some("antigravity"), Some("claude-code/sonnet")));
    assert!(!is_different_provider(Some("claude-code/sonnet"), Some("claude_code"), None));
}

#[test]
fn tick_clearance_rules() {
    let now = utc(2026, 5, 10, 14, 0, 0);
    let info = QuotaBlockInfo {
        provider: "claude".to_string(),
        provider_label: "Claude".to_string(),
        group_label: None,
        window_label: Some("5h".to_string()),
        resets_at: Some("2026-05-10T13:55:00Z".to_string()),
        resume_at: Some("2026-05-10T14:05:00Z".to_string()),
        raw_message: "limit".to_string(),
        hit_at: "2026-05-10T12:00:00Z".to_string(),
        auto_resume_scheduled: false,
        auto_resume_at: None,
    };

    // Before resume_at with still-exhausted cache -> keep blocked.
    let exhausted = mock_usage(UsageProviderId::Claude, 1.0, Some("2026-05-10T13:55:00Z"));
    assert!(!should_clear_on_tick(&info, Some(&exhausted), None, now));

    // Past resets_at with recovered cache -> clear.
    let recovered = mock_usage(UsageProviderId::Claude, 0.05, Some("2026-05-10T18:55:00Z"));
    assert!(should_clear_on_tick(&info, Some(&recovered), None, now));

    // Past resume_at even without cache -> clear.
    assert!(should_clear_on_tick(&info, None, None, utc(2026, 5, 10, 14, 5, 0)));
}

#[test]
fn db_persistence_and_bot_view_propagation() {
    let h = harness();
    let state = h.state;
    let bot_sid = seed_session(&state, PROJECT, None, Some("claude-code/sonnet"), SessionStatus::Idle);
    let bot = seed_bot(&state, PROJECT, bot_sid);
    let idle_sid = seed_session(&state, PROJECT, None, Some("claude-code/sonnet"), SessionStatus::Idle);
    let idle_bot = seed_bot(&state, PROJECT, idle_sid);
    let child_sid = seed_session(&state, PROJECT, Some(bot_sid), Some("claude-code/sonnet"), SessionStatus::Faulted);

    let info = QuotaBlockInfo {
        provider: "claude".to_string(),
        provider_label: "Claude".to_string(),
        group_label: None,
        window_label: Some("5h".to_string()),
        resets_at: Some("2026-05-10T15:00:00Z".to_string()),
        resume_at: Some("2026-05-10T15:05:00Z".to_string()),
        raw_message: "You've hit your 5-hour limit".to_string(),
        hit_at: "2026-05-10T14:00:00Z".to_string(),
        auto_resume_scheduled: false,
        auto_resume_at: None,
    };
    state.db.set_session_quota_blocked(&child_sid, Some(&info)).unwrap();

    let blocked = state.db.list_quota_blocked_sessions().unwrap();
    assert_eq!(blocked.len(), 1);
    assert_eq!(blocked[0].0, child_sid);
    assert_eq!(blocked[0].1, info);

    let view = build_bot_view(&state, bot, &std::collections::HashMap::new());
    assert_eq!(view.quota_blocked.as_ref(), Some(&info));

    // Unrelated idle bot on the same provider must NOT be marked quota-blocked.
    let idle_view = build_bot_view(&state, idle_bot, &std::collections::HashMap::new());
    assert_eq!(idle_view.quota_blocked, None);

    // Clearing the block removes it from list_quota_blocked_sessions.
    state.db.set_session_quota_blocked(&child_sid, None).unwrap();
    assert!(state.db.list_quota_blocked_sessions().unwrap().is_empty());
}

#[test]
fn held_messages_separates_compaction_and_quota_reset() {
    let dir = tempfile::tempdir().unwrap();
    let db = Database::open(dir.path().join("test.db")).unwrap();
    let project = crate::db::ProjectRecord {
        id: "proj-1".to_string(),
        path: dir.path().to_string_lossy().to_string(),
        name: "Test".to_string(),
        created_at: Utc::now(),
    };
    db.insert_project(&project).unwrap();
    let session = Session::new("Code", project.id, None);
    let sid = db.insert_session(&session).unwrap();

    let c_id = MessageId::new();
    let q_id = MessageId::new();
    db.hold_message(
        sid,
        &HeldMessage {
            id: c_id,
            group: c_id,
            content: "compaction msg".to_string(),
            model: None,
            origin: None,
            via: None,
            hold_reason: "compaction".to_string(),
            resume_at: None,
        },
    )
    .unwrap();
    db.hold_message(
        sid,
        &HeldMessage {
            id: q_id,
            group: q_id,
            content: "quota msg".to_string(),
            model: Some("claude-code/sonnet".to_string()),
            origin: None,
            via: None,
            hold_reason: "quota_reset".to_string(),
            resume_at: Some("2026-05-10T15:05:00Z".to_string()),
        },
    )
    .unwrap();

    let compaction_groups = db.all_held_groups_for_reason("compaction").unwrap();
    assert_eq!(compaction_groups, vec![(sid, c_id)]);

    let drained = db.drain_quota_held_messages(sid).unwrap();
    assert_eq!(drained.len(), 1);
    assert_eq!(drained[0].id, q_id);
    assert_eq!(drained[0].content, "quota msg");

    // Compaction message remains untouched.
    let remaining = db.held_messages(sid).unwrap();
    assert_eq!(remaining.len(), 1);
    assert_eq!(remaining[0].id, c_id);
}

#[test]
fn ensure_auto_resume_schedules_even_when_checkbox_disabled() {
    let h = harness();
    let state = h.state;
    let bot_sid = seed_session(&state, PROJECT, None, Some("claude-code/sonnet"), SessionStatus::Idle);
    let mut bot = seed_bot(&state, PROJECT, bot_sid);
    bot.quota_resume_enabled = false;
    state
        .db
        .update_bot(
            &bot.id,
            &crate::db_bots::BotPatch {
                quota_resume_enabled: Some(false),
                ..Default::default()
            },
        )
        .unwrap();

    let now = utc(2026, 5, 10, 12, 0, 0);
    let resume_at = utc(2026, 5, 10, 14, 15, 0);

    let first = ensure_auto_resume_for_session(
        &state,
        bot_sid,
        UsageProviderId::Claude,
        "All models",
        false,
        1.0,
        Some(resume_at),
        now,
    );
    assert_eq!(first, Some(resume_at));

    // Second call for the same reset window deduplicates instead of creating another automation.
    let second = ensure_auto_resume_for_session(
        &state,
        bot_sid,
        UsageProviderId::Claude,
        "All models",
        false,
        1.0,
        Some(resume_at),
        now,
    );
    assert_eq!(second, Some(resume_at));

    let autos = state.db.list_automations_for_bot(&bot.id).unwrap();
    assert_eq!(autos.len(), 1);
    assert!(autos[0].enabled);
    assert!(autos[0].name.starts_with(QUOTA_RESUME_AUTOMATION_PREFIX));
}

#[test]
fn preflight_exhausted_provider_persists_once_and_schedules_wakeup() {
    let h = harness();
    let state = h.state;
    let bot_sid = seed_session(&state, PROJECT, None, Some("claude-code/sonnet"), SessionStatus::Idle);
    let bot = seed_bot(&state, PROJECT, bot_sid);
    state
        .db
        .update_bot(
            &bot.id,
            &crate::db_bots::BotPatch {
                quota_resume_enabled: Some(false),
                ..Default::default()
            },
        )
        .unwrap();

    let now = utc(2026, 5, 10, 12, 0, 0);
    let usage = mock_usage(UsageProviderId::Claude, 1.0, Some("2026-05-10T14:11:00Z"));

    let info = preflight_exhausted_provider_with_usage(
        &state,
        bot_sid,
        None,
        now,
        |_| Some(usage.clone()),
    )
    .expect("should detect exhausted cached window");
    assert_eq!(info.provider, "claude");
    assert!(info.auto_resume_scheduled);
    assert_eq!(info.auto_resume_at.as_deref(), Some("2026-05-10T14:15:00Z"));
    assert_eq!(info.resume_at.as_deref(), Some("2026-05-10T14:15:00Z"));

    // Calling again for the same window must not emit a duplicate card or automation.
    let info2 = preflight_exhausted_provider_with_usage(
        &state,
        bot_sid,
        None,
        now,
        |_| Some(usage.clone()),
    )
    .expect("still exhausted");
    assert_eq!(info2.resets_at, info.resets_at);

    let messages = state.db.list_messages(&bot_sid).unwrap();
    let cards: Vec<_> = messages
        .iter()
        .filter(|m| m.content.starts_with(QUOTA_LIMIT_MARKER))
        .collect();
    assert_eq!(cards.len(), 1);
    assert_eq!(state.db.list_automations_for_bot(&bot.id).unwrap().len(), 1);
}

#[test]
fn rejects_long_prose_generic_rate_limit_and_4290() {
    let long_prose = format!("You've hit your limit {}", "word ".repeat(150));
    assert!(detect_quota_refusal(ExternalEngineKind::ClaudeCode, &long_prose).is_none());
    let many_lines = "You've hit your 5-hour limit\nline2\nline3\nline4\nline5";
    assert!(detect_quota_refusal(ExternalEngineKind::ClaudeCode, many_lines).is_none());
    assert!(detect_quota_refusal(ExternalEngineKind::Codex, "rate limit details for docs").is_none());
    assert!(detect_quota_refusal(ExternalEngineKind::ClaudeCode, "rate limit handling guide").is_none());
    assert!(detect_fatal_quota_line("[error] failed request id 4290").is_none());
    assert!(detect_fatal_quota_line("[error] HTTP 429 response").is_some());
}

#[test]
fn multi_group_does_not_bleed_across_groups() {
    let usage = ProviderUsage {
        id: UsageProviderId::Antigravity,
        label: "Antigravity".to_string(),
        plan: None,
        status: UsageStatus::Ok,
        message: None,
        fetched_at: None,
        can_refresh: true,
        groups: vec![
            UsageGroup {
                label: "Claude".to_string(),
                windows: vec![UsageWindow {
                    id: "5h".to_string(),
                    label: "5h".to_string(),
                    used_fraction: 1.0,
                    resets_at: Some("2026-05-10T16:00:00Z".to_string()),
                    multiplier: None,
                }],
            },
            UsageGroup {
                label: "Gemini".to_string(),
                windows: vec![UsageWindow {
                    id: "5h".to_string(),
                    label: "5h".to_string(),
                    used_fraction: 0.1,
                    resets_at: Some("2026-05-10T16:00:00Z".to_string()),
                    multiplier: None,
                }],
            },
        ],
        headline: None,
    };
    assert!(find_exhausted_window(&usage, Some("antigravity/gemini-2.5-pro")).is_none());
    let (g, _) = find_exhausted_window(&usage, Some("antigravity/claude-sonnet")).unwrap();
    assert_eq!(g.label, "Claude");
    assert!(is_different_quota_lane(
        Some("antigravity/claude-sonnet"),
        Some("antigravity"),
        Some("antigravity/gemini-2.5-pro"),
    ));
    assert!(!is_different_quota_lane(
        Some("antigravity/gemini-2.5-pro"),
        Some("antigravity"),
        Some("antigravity/gemini-2.5-flash"),
    ));
}

#[test]
fn clears_unknown_reset_on_recovery_or_ttl() {
    let info = QuotaBlockInfo {
        provider: "claude".to_string(),
        provider_label: "Claude".to_string(),
        group_label: None,
        window_label: Some("5h".to_string()),
        resets_at: None,
        resume_at: None,
        raw_message: "limit".to_string(),
        hit_at: "2026-05-10T10:00:00Z".to_string(),
        auto_resume_scheduled: false,
        auto_resume_at: None,
    };
    let still_exhausted = mock_usage(UsageProviderId::Claude, 1.0, None);
    let recovered = mock_usage(UsageProviderId::Claude, 0.2, None);

    assert!(!should_clear_on_tick(&info, Some(&still_exhausted), None, utc(2026, 5, 10, 12, 0, 0)));
    assert!(should_clear_on_tick(&info, Some(&recovered), None, utc(2026, 5, 10, 12, 0, 0)));
    assert!(should_clear_on_tick(&info, None, None, utc(2026, 5, 10, 15, 0, 0)));
}

#[tokio::test]
async fn model_switch_and_skip_preflight_bypass_stale_quota_hold() {
    let h = harness();
    let state = h.state;
    let sid = seed_session(&state, PROJECT, None, Some("claude-code/sonnet"), SessionStatus::Idle);
    let info = QuotaBlockInfo {
        provider: "claude".to_string(),
        provider_label: "Claude".to_string(),
        group_label: None,
        window_label: Some("5h".to_string()),
        resets_at: Some("2026-05-10T15:00:00Z".to_string()),
        resume_at: Some("2026-05-10T15:05:00Z".to_string()),
        raw_message: "limit".to_string(),
        hit_at: "2026-05-10T14:00:00Z".to_string(),
        auto_resume_scheduled: false,
        auto_resume_at: None,
    };
    state.db.set_session_quota_blocked(&sid, Some(&info)).unwrap();
    let q_id = MessageId::new();
    state
        .db
        .hold_message(
            sid,
            &HeldMessage {
                id: q_id,
                group: q_id,
                content: "queued while blocked".to_string(),
                model: Some("claude-code/sonnet".to_string()),
                origin: None,
                via: None,
                hold_reason: "quota_reset".to_string(),
                resume_at: info.resume_at.clone(),
            },
        )
        .unwrap();

    // Force-send / wake-up bypass must not re-hold behind the quota block.
    assert!(crate::held_messages::should_hold_reason_with_opts(&state, sid, None, true).is_none());

    // Switching to another provider clears quota_blocked and drains old quota holds.
    assert!(
        crate::held_messages::should_hold_reason_with_opts(&state, sid, Some("codex/gpt-5"), false)
            .is_none()
    );
    assert!(state.db.get_session(&sid).unwrap().unwrap().quota_blocked.is_none());
    assert!(state.db.held_messages(sid).unwrap().is_empty());
    // The old hold is sent on, not thrown away.
    for _ in 0..400 {
        if state.db.message_exists(q_id).unwrap() {
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    }
    panic!("the quota-held message was lost");
}

#[test]
fn multi_group_existing_block_dedups_automation_name() {
    let h = harness();
    let state = h.state;
    let bot_sid = seed_session(&state, PROJECT, None, Some("antigravity/gemini-2.5-pro"), SessionStatus::Idle);
    let bot = seed_bot(&state, PROJECT, bot_sid);
    let now = utc(2026, 5, 10, 12, 0, 0);
    let info = QuotaBlockInfo {
        provider: "antigravity".to_string(),
        provider_label: "Antigravity".to_string(),
        group_label: Some("Gemini".to_string()),
        window_label: Some("5h".to_string()),
        resets_at: Some("2026-05-10T14:11:00Z".to_string()),
        resume_at: Some("2026-05-10T14:15:00Z".to_string()),
        raw_message: "quota reached".to_string(),
        hit_at: "2026-05-10T12:00:00Z".to_string(),
        auto_resume_scheduled: false,
        auto_resume_at: None,
    };

    ensure_auto_resume_for_existing_block(&state, bot_sid, &info, now);
    ensure_auto_resume_for_existing_block(&state, bot_sid, &info, now);
    let autos = state.db.list_automations_for_bot(&bot.id).unwrap();
    assert_eq!(autos.len(), 1);
    assert_eq!(autos[0].name, "Quota reset follow-up (Antigravity - Gemini)");
}

#[test]
fn persist_quota_limit_card_emits_message_added() {
    let h = harness();
    let state = h.state;
    let sid = seed_session(&state, PROJECT, None, Some("claude-code/sonnet"), SessionStatus::Idle);
    let mut rx = state.event_bus.subscribe();
    let raw = mahcode_core::Message::assistant(sid, "You've hit your 5-hour limit");
    state.db.insert_message(&raw).unwrap();

    persist_quota_limit_card(&state, sid, ExternalEngineKind::ClaudeCode, "[[mahcode:quota-limit]]\n{}");
    let event = rx.try_recv().expect("expected MessageAdded event");
    match event {
        SystemEvent::MessageAdded {
            session_id,
            message_id,
            role,
            content,
        } => {
            assert_eq!(session_id, sid);
            assert_eq!(message_id, raw.id);
            assert_eq!(role, "assistant");
            assert!(content.starts_with(QUOTA_LIMIT_MARKER));
        }
        other => panic!("unexpected event: {other:?}"),
    }
}

#[test]
fn parse_clock_reset_skips_non_time_resets_and_handles_dst_gap() {
    let now = utc(2026, 5, 10, 12, 0, 0);
    let dt = extract_reset_at_from_text("counter resets soon; actual resets 5:20pm (Europe/Helsinki)", now)
        .unwrap();
    assert_eq!(dt, utc(2026, 5, 10, 14, 20, 0));

    // Europe/Helsinki springs forward from 03:00 to 04:00 on 2026-03-29.
    let dst_now = utc(2026, 3, 29, 0, 0, 0);
    let dst_dt = extract_reset_at_from_text("resets 3:30am (Europe/Helsinki)", dst_now).unwrap();
    // 03:30 doesn't exist -> shifted to 04:30 EEST (UTC+3) = 01:30 UTC.
    assert_eq!(dst_dt, utc(2026, 3, 29, 1, 30, 0));
}
