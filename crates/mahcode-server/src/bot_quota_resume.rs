//! Deterministic proactive quota-reset follow-up scheduler for Project Bots.
//!
//! When a bot has `quota_resume_enabled = true` and is either running, faulted,
//! has queued turns/pending permissions, or owns/tracks any active or faulted
//! managed session or nested subagent, this module inspects the already-cached
//! usage snapshot for the relevant CLI provider(s). If a matching `5h` quota
//! window has reached >= 90% and has a future `resets_at`, it schedules a
//! single idempotent one-shot automation shortly after the reset boundary.
//!
//! Zero LLM calls and zero extra HTTP/CLI polling.

use std::collections::HashSet;

use chrono::{DateTime, Duration, Utc};
use mahcode_core::{ProcessHost, SessionId, SessionStatus};

use crate::automation_schedule::Schedule;
use crate::automations::{self, AutomationPatch, MAX_NAME_CHARS};
use crate::db::automations::AutomationRecord;
use crate::db_bots::BotRecord;
use crate::usage_map::{provider_label, provider_usage};
use crate::usage_overview::{ProviderUsage, UsageGroup, UsageProviderId, UsageWindow};
use crate::{AppState, SessionRecord};

/// Minimum 5h window utilization required to schedule a quota-reset reminder.
pub const QUOTA_TRIGGER_THRESHOLD: f64 = 0.90;

const RESET_BUFFER_MINUTES: i64 = 2;
const ROUND_BOUNDARY_SECS: i64 = 5 * 60;
const DEDUP_WINDOW_MINUTES: i64 = 15;
const NAME_PREFIX: &str = "Quota reset follow-up";

/// Add a 2-minute safety buffer to `resets_at` and round **up** to the next
/// 5-minute UTC boundary. Returns `None` when `resets_at <= now`.
pub fn compute_quota_resume_at(
    resets_at: DateTime<Utc>,
    now: DateTime<Utc>,
) -> Option<DateTime<Utc>> {
    if resets_at <= now {
        return None;
    }
    let buffered = resets_at + Duration::minutes(RESET_BUFFER_MINUTES);
    let secs = buffered.timestamp();
    let nanos = buffered.timestamp_subsec_nanos();
    let rem = secs.rem_euclid(ROUND_BOUNDARY_SECS);
    if rem == 0 && nanos == 0 {
        return DateTime::from_timestamp(secs, 0);
    }
    DateTime::from_timestamp(secs - rem + ROUND_BOUNDARY_SECS, 0)
}

/// Map a session's `selected_model` (falling back to `last_engine`) to a
/// [`UsageProviderId`]. Non-CLI / direct API models return `None`.
pub fn model_to_provider(
    model: Option<&str>,
    last_engine: Option<&str>,
) -> Option<UsageProviderId> {
    if let Some(raw) = model.map(str::trim).filter(|m| !m.is_empty()) {
        let lower = raw.to_ascii_lowercase();
        if let Some((prefix, _)) = lower.split_once('/') {
            return match prefix {
                "claude-code" => Some(UsageProviderId::Claude),
                "codex" => Some(UsageProviderId::Codex),
                "antigravity" => Some(UsageProviderId::Antigravity),
                "opencode-go" => Some(UsageProviderId::OpenCodeGo),
                _ => None,
            };
        }
    }
    match last_engine.map(str::trim).map(str::to_ascii_lowercase).as_deref() {
        Some("claude") | Some("claude_code") => Some(UsageProviderId::Claude),
        Some("codex") => Some(UsageProviderId::Codex),
        Some("antigravity") => Some(UsageProviderId::Antigravity),
        _ => None,
    }
}

/// Score how well `group_label` matches a `model_hint` string.
pub(crate) fn group_match_score(group_label: &str, model_hint: &str) -> usize {
    let group_lower = group_label.to_ascii_lowercase();
    let hint_lower = model_hint.to_ascii_lowercase();
    let model_part = hint_lower.split_once('/').map_or(hint_lower.as_str(), |(_, m)| m);

    let tokens: Vec<&str> = group_lower
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|t| t.len() >= 3 && !matches!(*t, "all" | "models" | "model" | "and" | "the" | "for"))
        .collect();
    if tokens.is_empty() {
        return 0;
    }
    let mut score = 0usize;
    for tok in tokens {
        if model_part.contains(tok) {
            score += 2;
        }
    }
    // Common family aliases used by Antigravity model IDs.
    if group_lower.contains("claude")
        && (model_part.contains("opus") || model_part.contains("sonnet") || model_part.contains("haiku"))
    {
        score += 1;
    }
    if group_lower.contains("gemini")
        && (model_part.contains("flash") || model_part.contains("pro") || model_part.contains("neon") || model_part.contains("carbon") || model_part.contains("helium") || model_part.contains("hydrogen"))
    {
        score += 1;
    }
    score
}

/// Select the relevant `5h` window for `provider`, preferring the group that
/// matches `model_hint` when multiple groups exist, then the headline group,
/// then any `5h` window with the highest utilization.
pub fn find_5h_window<'a>(
    usage: &'a ProviderUsage,
    model_hint: Option<&str>,
) -> Option<(&'a UsageGroup, &'a UsageWindow)> {
    // 1. Model-specific group match (primarily for multi-group providers like Antigravity).
    if usage.groups.len() > 1
        && let Some(hint) = model_hint.map(str::trim).filter(|s| !s.is_empty())
    {
        let best = usage
            .groups
            .iter()
            .filter_map(|group| {
                let win = group.windows.iter().find(|w| w.id == "5h")?;
                let score = group_match_score(&group.label, hint);
                (score > 0).then_some((score, group, win))
            })
            .max_by_key(|(score, _, _)| *score);
        if let Some((_, group, win)) = best {
            return Some((group, win));
        }
    }

    // 2. Headline group's 5h window.
    if let Some(headline) = &usage.headline
        && let Some(group) = usage.groups.iter().find(|g| g.label == headline.group)
        && let Some(win) = group.windows.iter().find(|w| w.id == "5h")
    {
        return Some((group, win));
    }

    // 3. Fallback: highest-used 5h window across all groups.
    usage
        .groups
        .iter()
        .filter_map(|group| {
            let win = group.windows.iter().find(|w| w.id == "5h")?;
            Some((group, win))
        })
        .max_by(|(_, a), (_, b)| a.used_fraction.total_cmp(&b.used_fraction))
}

/// Build the automation display label for a provider (and optional group).
pub fn reminder_label(provider: UsageProviderId, multi_group: bool, group_label: &str) -> String {
    let base = provider_label(provider);
    if multi_group
        && !group_label.trim().is_empty()
        && !group_label.eq_ignore_ascii_case("all models")
    {
        format!("{base} - {}", group_label.trim())
    } else {
        base.to_string()
    }
}

/// Build the deterministic automation name (`<= 80` chars).
pub fn reminder_name(label: &str) -> String {
    let raw = format!("{NAME_PREFIX} ({label})");
    if raw.chars().count() <= MAX_NAME_CHARS {
        return raw;
    }
    let truncated: String = raw.chars().take(MAX_NAME_CHARS - 1).collect();
    format!("{truncated})")
}

/// Build the follow-up prompt sent to the bot after the quota resets.
pub fn reminder_prompt(label: &str, used_fraction: f64) -> String {
    let pct = (used_fraction * 100.0).round().clamp(0.0, 100.0) as u32;
    format!(
        "The {label} 5h quota was at {pct}% and should now be reset. \
         Please check the status of your managed sessions and subagents, \
         and resume or continue any failed or incomplete work."
    )
}

/// Find an enabled one-shot reminder timestamp matching `target_name` within
/// ±15 minutes of `resume_at`, if one already exists.
pub fn find_duplicate_reminder_at(
    existing: &[AutomationRecord],
    target_name: &str,
    resume_at: DateTime<Utc>,
) -> Option<DateTime<Utc>> {
    let max_delta = Duration::minutes(DEDUP_WINDOW_MINUTES);
    existing.iter().find_map(|record| {
        if !record.enabled || record.name != target_name {
            return None;
        }
        let Schedule::Once { at } = serde_json::from_str::<Schedule>(&record.schedule_json).ok()?
        else {
            return None;
        };
        let scheduled = DateTime::parse_from_rfc3339(&at).ok()?.with_timezone(&Utc);
        let delta = scheduled - resume_at;
        (delta.abs() <= max_delta).then_some(scheduled)
    })
}

/// Force-schedule a one-shot wake-up automation for `bot` at `resume_at`
/// (deduplicated via [`find_duplicate_reminder_at`]), **regardless** of
/// `bot.quota_resume_enabled`. Used on actual quota hits and when queueing
/// user follow-up messages while out of quota.
#[allow(clippy::too_many_arguments)]
pub(crate) fn ensure_quota_wakeup_automation(
    state: &AppState,
    bot: &BotRecord,
    provider: UsageProviderId,
    group_label: &str,
    multi_group: bool,
    used_fraction: f64,
    resume_at: DateTime<Utc>,
    now: DateTime<Utc>,
) -> Option<DateTime<Utc>> {
    let label = reminder_label(provider, multi_group, group_label);
    let name = reminder_name(&label);
    let existing = state.db.list_automations_for_bot(&bot.id).unwrap_or_default();
    if let Some(scheduled) = find_duplicate_reminder_at(&existing, &name, resume_at) {
        return Some(scheduled);
    }
    let patch = AutomationPatch {
        name: Some(name),
        project_id: Some(bot.project_id.clone()),
        prompt: Some(reminder_prompt(&label, used_fraction)),
        schedule: Some(Schedule::Once {
            at: resume_at.to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
        }),
        enabled: Some(true),
        overlap: Some("skip".to_string()),
        catch_up: Some("run_once".to_string()),
        target_bot_id: Some(Some(bot.id.clone())),
        ..Default::default()
    };
    match automations::create(state, patch, now) {
        Ok(record) => {
            if let Ok(Some(limit)) = state.db.turn_limit(&bot.session_id)
                && let Err(error) = state.db.limit_automation(&record.id, &limit)
            {
                tracing::warn!(%error, "quota resume: could not limit the follow-up");
            }
            tracing::info!(
                bot_id = %bot.id,
                automation_id = %record.id,
                provider = provider.as_str(),
                group = %group_label,
                used_fraction,
                resume_at = %resume_at,
                "ensured quota-reset wake-up automation"
            );
            Some(resume_at)
        }
        Err(err) => {
            tracing::warn!(
                bot_id = %bot.id,
                provider = provider.as_str(),
                error = %err,
                "failed to ensure quota-reset wake-up automation"
            );
            None
        }
    }
}

/// Return `true` when `existing` already contains an enabled one-shot reminder
/// with `target_name` scheduled within ±15 minutes of `resume_at`.
pub fn is_duplicate_reminder(
    existing: &[AutomationRecord],
    target_name: &str,
    resume_at: DateTime<Utc>,
) -> bool {
    find_duplicate_reminder_at(existing, target_name, resume_at).is_some()
}

/// Read a provider's already-cached usage snapshot without making any network,
/// CLI, or disk calls.
pub(crate) fn read_cached_provider_usage(
    state: &AppState,
    provider: UsageProviderId,
) -> Option<ProviderUsage> {
    match provider {
        UsageProviderId::Claude => {
            let (snap, plan) = crate::claude_quota::ClaudeQuotaCache::shared().peek_cached()?;
            Some(provider_usage(provider, &snap, true, plan))
        }
        UsageProviderId::Codex => {
            let (snap, plan) = crate::codex_quota::CodexQuotaCache::shared().peek_cached()?;
            Some(provider_usage(provider, &snap, true, plan))
        }
        UsageProviderId::Antigravity => {
            let snap = state.antigravity_quota.peek_cached()?;
            Some(provider_usage(provider, &snap, true, None))
        }
        UsageProviderId::OpenCodeGo => {
            let snap = state.opencode_quota.peek_cached()?;
            Some(provider_usage(provider, &snap, true, None))
        }
    }
}

/// True when `session` is running, faulted, has queued turns, has pending
/// permission prompts, has an active cancellation handle, or owns a running
/// background process.
pub(crate) fn session_is_active_or_faulted(state: &AppState, session: &SessionRecord) -> bool {
    if matches!(session.status, SessionStatus::Running | SessionStatus::Faulted) {
        return true;
    }
    if state.db.turn_queue_depth(session.id) > 0 {
        return true;
    }
    if !state.permission_service.pending_for_session(session.id).is_empty() {
        return true;
    }
    if state
        .active_cancellations
        .read()
        .ok()
        .is_some_and(|map| map.contains_key(&session.id))
    {
        return true;
    }
    state
        .processes
        .list(session.id)
        .iter()
        .any(|proc| proc.is_running())
}

/// Evaluate a single bot using the supplied cached-usage lookup function and
/// create any missing one-shot quota-reset follow-up automations.
pub(crate) fn evaluate_bot_with_usage(
    state: &AppState,
    bot: &BotRecord,
    usage_lookup: impl Fn(UsageProviderId) -> Option<ProviderUsage>,
    provider_filter: Option<UsageProviderId>,
    now: DateTime<Utc>,
) -> Vec<AutomationRecord> {
    if !bot.quota_resume_enabled {
        return Vec::new();
    }

    let scope = match state.db.list_bot_session_scope(&bot.session_id) {
        Ok(rows) => rows,
        Err(err) => {
            tracing::warn!(bot_id = %bot.id, error = %err, "quota resume: failed to query bot session scope");
            return Vec::new();
        }
    };

    let active_sessions: Vec<&SessionRecord> = scope
        .iter()
        .filter(|s| session_is_active_or_faulted(state, s))
        .collect();
    if active_sessions.is_empty() {
        return Vec::new();
    }

    // Collect candidate (provider, model_hint) pairs from the bot's own session
    // plus every active/faulted managed or descendant session.
    let mut candidates: Vec<(UsageProviderId, Option<String>)> = Vec::new();
    if let Some(bot_session) = scope.iter().find(|s| s.id == bot.session_id)
        && let Some(provider) =
            model_to_provider(bot_session.selected_model.as_deref(), bot_session.last_engine.as_deref())
    {
        candidates.push((provider, bot_session.selected_model.clone()));
    }
    for session in &active_sessions {
        if session.id == bot.session_id {
            continue;
        }
        if let Some(provider) =
            model_to_provider(session.selected_model.as_deref(), session.last_engine.as_deref())
        {
            candidates.push((provider, session.selected_model.clone()));
        }
    }

    let existing = state.db.list_automations_for_bot(&bot.id).unwrap_or_default();
    let mut seen_names: HashSet<String> = HashSet::new();
    let mut created = Vec::new();

    for (provider, model_hint) in candidates {
        if provider_filter.is_some_and(|filter| filter != provider) {
            continue;
        }
        let Some(usage) = usage_lookup(provider) else {
            continue;
        };
        let Some((group, window)) = find_5h_window(&usage, model_hint.as_deref()) else {
            continue;
        };
        if !window.used_fraction.is_finite() || window.used_fraction < QUOTA_TRIGGER_THRESHOLD {
            continue;
        }
        let Some(resets_raw) = window.resets_at.as_deref() else {
            continue;
        };
        let Ok(resets_dt) = DateTime::parse_from_rfc3339(resets_raw) else {
            continue;
        };
        let Some(resume_at) = compute_quota_resume_at(resets_dt.with_timezone(&Utc), now) else {
            continue;
        };

        let label = reminder_label(provider, usage.groups.len() > 1, &group.label);
        let name = reminder_name(&label);
        if !seen_names.insert(name.clone()) {
            continue;
        }
        if is_duplicate_reminder(&existing, &name, resume_at) {
            continue;
        }

        let patch = AutomationPatch {
            name: Some(name),
            project_id: Some(bot.project_id.clone()),
            prompt: Some(reminder_prompt(&label, window.used_fraction)),
            schedule: Some(Schedule::Once {
                at: resume_at.to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
            }),
            enabled: Some(true),
            overlap: Some("skip".to_string()),
            catch_up: Some("run_once".to_string()),
            target_bot_id: Some(Some(bot.id.clone())),
            ..Default::default()
        };
        match automations::create(state, patch, now) {
            Ok(record) => {
                // Following up a turn that answered another bot.
                if let Ok(Some(limit)) = state.db.turn_limit(&bot.session_id)
                    && let Err(error) = state.db.limit_automation(&record.id, &limit)
                {
                    tracing::warn!(%error, "quota resume: could not limit the follow-up");
                }
                tracing::info!(
                    bot_id = %bot.id,
                    automation_id = %record.id,
                    provider = provider.as_str(),
                    group = %group.label,
                    used_fraction = window.used_fraction,
                    resume_at = %resume_at,
                    "scheduled proactive quota-reset follow-up"
                );
                created.push(record);
            }
            Err(err) => {
                tracing::warn!(
                    bot_id = %bot.id,
                    provider = provider.as_str(),
                    error = %err,
                    "failed to schedule proactive quota-reset follow-up"
                );
            }
        }
    }

    created
}

/// Evaluate all enabled bots after `provider`'s cached usage snapshot updates.
pub(crate) fn check_for_provider(state: AppState, provider: UsageProviderId) {
    let Ok(bots) = state.db.list_bots(None) else {
        return;
    };
    let now = Utc::now();
    for bot in bots.into_iter().filter(|b| b.quota_resume_enabled) {
        let _ = evaluate_bot_with_usage(
            &state,
            &bot,
            |id| read_cached_provider_usage(&state, id),
            Some(provider),
            now,
        );
    }
}

/// Evaluate any enabled bot that owns or is an ancestor of `session_id`,
/// reading only in-memory cached usage snapshots.
pub(crate) fn check_for_session(state: AppState, session_id: SessionId) {
    let Ok(bots) = state.db.list_bots(None) else {
        return;
    };
    let now = Utc::now();
    for bot in bots.into_iter().filter(|b| b.quota_resume_enabled) {
        let in_scope = if bot.session_id == session_id {
            true
        } else {
            state
                .db
                .list_bot_session_scope(&bot.session_id)
                .map(|rows| rows.iter().any(|s| s.id == session_id))
                .unwrap_or(false)
        };
        if !in_scope {
            continue;
        }
        let _ = evaluate_bot_with_usage(
            &state,
            &bot,
            |id| read_cached_provider_usage(&state, id),
            None,
            now,
        );
    }
}

/// Non-blocking spawn wrapper for usage-update hooks.
pub(crate) fn spawn_check_for_provider(state: &AppState, provider: UsageProviderId) {
    if cfg!(test) {
        return;
    }
    let state = state.clone();
    tokio::spawn(async move {
        tokio::task::spawn_blocking(move || check_for_provider(state, provider)).await.ok();
    });
}

/// Non-blocking spawn wrapper for session-status hooks.
pub(crate) fn spawn_check_for_session(state: &AppState, session_id: SessionId) {
    if cfg!(test) {
        return;
    }
    let state = state.clone();
    tokio::spawn(async move {
        tokio::task::spawn_blocking(move || check_for_session(state, session_id)).await.ok();
    });
}

#[cfg(test)]
#[path = "bot_quota_resume_tests.rs"]
mod tests;
