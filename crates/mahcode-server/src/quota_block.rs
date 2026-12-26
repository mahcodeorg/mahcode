//! Structured quota-limit detection, reset-time extraction, per-session
//! `quota_blocked` persistence helpers, and periodic quota-release tick.

use std::time::Duration;

use chrono::{DateTime, NaiveTime, SecondsFormat, TimeZone, Utc};
use chrono_tz::Tz;
use mahcode_core::{SessionId, SystemEvent};
use serde::{Deserialize, Serialize};

use crate::AppState;
use crate::automation_schedule::Schedule;
use crate::bot_quota_resume::{
    compute_quota_resume_at, find_5h_window, model_to_provider, read_cached_provider_usage,
};
use crate::dispatch_external::ExternalEngineKind;
use crate::usage_overview::{ProviderUsage, UsageGroup, UsageProviderId, UsageWindow};

/// Transcript marker prefix emitted for quota-limit assistant cards.
pub const QUOTA_LIMIT_MARKER: &str = "[[mahcode:quota-limit]]";

/// Prefix of bot quota-reset follow-up automations created by `bot_quota_resume`.
pub const QUOTA_RESUME_AUTOMATION_PREFIX: &str = "Quota reset follow-up";

/// Utilization threshold above which a cached window is treated as exhausted.
const EXHAUSTED_USED_THRESHOLD: f64 = 0.99;

/// Interval for the background quota-release tick.
pub const QUOTA_RELEASE_TICK_INTERVAL: Duration = Duration::from_secs(30);

/// When a `Quota reset follow-up` automation is due within this window, let the
/// automation deliver the combined ping + held messages instead of racing it.
pub const AUTOMATION_HANDOFF_GRACE_SECS: i64 = 90;

/// Structured metadata persisted on a session that hit a provider quota limit.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct QuotaBlockInfo {
    /// `"claude"` | `"codex"` | `"antigravity"` | `"opencode"`
    pub provider: String,
    /// `"Claude"` | `"Codex"` | `"Antigravity"` | `"OpenCode Go"`
    pub provider_label: String,
    /// Window label when known (e.g. `"5h"`, `"weekly"`).
    pub window_label: Option<String>,
    /// RFC3339 UTC timestamp when the provider says the window resets.
    pub resets_at: Option<String>,
    /// RFC3339 UTC timestamp buffered via `compute_quota_resume_at`.
    pub resume_at: Option<String>,
    /// Raw error or refusal message observed from the engine.
    pub raw_message: String,
    /// RFC3339 UTC timestamp when the quota block was recorded.
    pub hit_at: String,
    /// Whether an enabled `Quota reset follow-up` automation is scheduled.
    pub auto_resume_scheduled: bool,
    /// RFC3339 UTC timestamp of the matching scheduled automation, if any.
    pub auto_resume_at: Option<String>,
}

/// Format a structured quota-limit transcript marker for frontend card rendering.
pub fn format_quota_limit_marker(info: &QuotaBlockInfo) -> String {
    let json = serde_json::to_string(info).unwrap_or_else(|_| "{}".to_string());
    format!("{QUOTA_LIMIT_MARKER}\n{json}")
}

/// Canonical provider slug stored in `QuotaBlockInfo::provider`.
pub fn provider_slug(provider: UsageProviderId) -> &'static str {
    match provider {
        UsageProviderId::Claude => "claude",
        UsageProviderId::Codex => "codex",
        UsageProviderId::Antigravity => "antigravity",
        UsageProviderId::OpenCodeGo => "opencode",
    }
}

/// Display label stored in `QuotaBlockInfo::provider_label`.
pub fn provider_display_label(provider: UsageProviderId) -> &'static str {
    match provider {
        UsageProviderId::Claude => "Claude",
        UsageProviderId::Codex => "Codex",
        UsageProviderId::Antigravity => "Antigravity",
        UsageProviderId::OpenCodeGo => "OpenCode Go",
    }
}

/// Map an external engine kind to its usage provider id.
pub fn engine_to_provider(engine: ExternalEngineKind) -> UsageProviderId {
    match engine {
        ExternalEngineKind::Antigravity => UsageProviderId::Antigravity,
        ExternalEngineKind::ClaudeCode => UsageProviderId::Claude,
        ExternalEngineKind::Codex => UsageProviderId::Codex,
    }
}

/// Return `true` when `new_model` explicitly switches to a different provider
/// than `(old_model, old_engine)`.
pub fn is_different_provider(
    old_model: Option<&str>,
    old_engine: Option<&str>,
    new_model: Option<&str>,
) -> bool {
    let Some(new_model) = new_model.map(str::trim).filter(|m| !m.is_empty()) else {
        return false;
    };
    let old_provider = model_to_provider(old_model, old_engine);
    let new_provider = model_to_provider(Some(new_model), None);
    match (old_provider, new_provider) {
        (Some(a), Some(b)) => a != b,
        (Some(_), None) => true,
        (None, Some(_)) => true,
        (None, None) => false,
    }
}

/// Detect a quota-limit refusal message in assistant final text / stderr.
/// Replaces the legacy `quota_refusal` helper across Claude, Antigravity, and Codex.
pub fn detect_quota_refusal(engine: ExternalEngineKind, text: &str) -> Option<String> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return None;
    }
    let lower = trimmed.to_ascii_lowercase();
    let lower_body = lower.strip_prefix("> codex:").unwrap_or(&lower).trim_start();

    let matched = match engine {
        ExternalEngineKind::ClaudeCode => {
            is_claude_quota_text(lower_body)
        }
        ExternalEngineKind::Antigravity => {
            is_antigravity_quota_text(lower_body)
        }
        ExternalEngineKind::Codex => {
            is_codex_quota_text(lower_body)
        }
    };
    matched.then(|| trimmed.to_string())
}

fn is_claude_quota_text(lower: &str) -> bool {
    let body = strip_error_prefix(lower);
    if body.starts_with("rate_limit_error") || body.starts_with("rate limit") {
        return true;
    }
    if hit_your_limit_phrase_at_start(body) {
        return true;
    }
    ["you've hit your usage limit", "you have hit your usage limit"]
        .iter()
        .any(|p| body.starts_with(p))
}

fn strip_error_prefix(lower: &str) -> &str {
    let mut s = lower.trim_start();
    for prefix in ["api error:", "error:", "fatal:", "[error]"] {
        if let Some(rest) = s.strip_prefix(prefix) {
            s = rest.trim_start();
        }
    }
    s
}

fn hit_your_limit_phrase_at_start(lower: &str) -> bool {
    for prefix in ["you've hit your ", "you have hit your "] {
        if let Some(rest) = lower.strip_prefix(prefix)
            && rest.len() <= 160
            && rest.contains("limit")
        {
            return true;
        }
    }
    false
}

fn is_antigravity_quota_text(lower: &str) -> bool {
    let body = strip_error_prefix(lower);
    if ["individual quota reached", "resource_exhausted"]
        .iter()
        .any(|p| body.starts_with(p))
    {
        return true;
    }
    body.starts_with("agy_error")
        && (body.contains("quota") || body.contains("429") || body.contains("exhausted") || body.contains("limit"))
}

fn is_codex_quota_text(lower: &str) -> bool {
    let body = strip_error_prefix(lower);
    [
        "you've hit your usage limit",
        "you have hit your usage limit",
        "usage limit",
        "rate limit",
        "rate_limit",
        "too many requests",
        "http 429",
        "429",
        "resource_exhausted",
        "individual quota reached",
        "quota exceeded",
        "quota reached",
    ]
    .iter()
    .any(|marker| body.starts_with(marker))
}

/// Detect a fatal quota error line on stdout/stderr.
pub fn detect_fatal_quota_line(line: &str) -> Option<String> {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return None;
    }
    let lower = trimmed.to_ascii_lowercase();
    let diagnostic = [
        "agy_error",
        "error",
        "fatal",
        "[error]",
        "http 429",
        "resource_exhausted",
        "individual quota reached",
        "rate_limit_error",
        "turn.failed",
    ]
    .iter()
    .any(|prefix| lower.starts_with(prefix) || lower.contains("rate_limit_error") || lower.contains("turn.failed"))
        || serde_json::from_str::<serde_json::Value>(trimmed)
            .ok()
            .is_some_and(|value| {
                value.get("error").is_some_and(|error| !error.is_null())
                    || ["type", "event"]
                        .iter()
                        .any(|key| matches!(value.get(key).and_then(|v| v.as_str()), Some("error" | "turn.failed")))
            });
    let quota = [
        "resource_exhausted",
        "individual quota reached",
        "usage limit",
        "rate limit",
        "rate_limit_error",
        "429",
        "too many requests",
        "quota",
    ]
    .iter()
    .any(|marker| lower.contains(marker))
        || hit_your_limit_phrase_at_start(strip_error_prefix(&lower));
    (diagnostic && quota).then(|| trimmed.to_string())
}

/// Returns `true` when `text` contains no real assistant prose beyond a quota
/// refusal message (or is empty).
pub fn is_quota_refusal_only(engine: ExternalEngineKind, text: &str) -> bool {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return true;
    }
    detect_quota_refusal(engine, trimmed).is_some()
        || detect_fatal_quota_line(trimmed).is_some()
}

/// Extract a window label (`"5h"`, `"weekly"`, etc.) from free-form refusal text.
pub fn window_label_from_text(text: &str) -> Option<String> {
    let lower = text.to_ascii_lowercase();
    if lower.contains("5-hour") || lower.contains("5 hour") || lower.contains("5h ") || lower.contains("5h limit") {
        return Some("5h".to_string());
    }
    if lower.contains("weekly") || lower.contains("7-day") || lower.contains("7 day") {
        return Some("weekly".to_string());
    }
    if lower.contains("daily") || lower.contains("24-hour") || lower.contains("24 hour") {
        return Some("daily".to_string());
    }
    if lower.contains("extra usage") {
        return Some("extra".to_string());
    }
    None
}

/// Find an exhausted window in a cached provider usage snapshot (preferring
/// the matching `5h` window, otherwise any window with `used_fraction >= 0.99`).
pub fn find_exhausted_window<'a>(
    usage: &'a ProviderUsage,
    model_hint: Option<&str>,
) -> Option<(&'a UsageGroup, &'a UsageWindow)> {
    if let Some((group, win)) = find_5h_window(usage, model_hint)
        && win.used_fraction.is_finite()
        && win.used_fraction >= EXHAUSTED_USED_THRESHOLD
    {
        return Some((group, win));
    }
    usage.groups.iter().find_map(|group| {
        let win = group
            .windows
            .iter()
            .find(|w| w.used_fraction.is_finite() && w.used_fraction >= EXHAUSTED_USED_THRESHOLD)?;
        Some((group, win))
    })
}

/// Parse a reset timestamp from provider error text:
/// 1. Relative durations via `mahcode_agent::quota_window::parse_reset_duration`
/// 2. Clock time + optional IANA timezone, e.g. `resets 5:20pm (Europe/Helsinki)`
///    or `resets 17:20 (UTC)` (picking the next future occurrence after `now`).
pub fn extract_reset_at_from_text(text: &str, now: DateTime<Utc>) -> Option<DateTime<Utc>> {
    if let Some(dur) = mahcode_agent::quota_window::parse_reset_duration(text) {
        let secs = dur.as_secs().min(i64::MAX as u64) as i64;
        if secs > 0 {
            return Some(now + chrono::Duration::seconds(secs));
        }
    }
    parse_clock_reset(text, now)
}

fn parse_clock_reset(text: &str, now: DateTime<Utc>) -> Option<DateTime<Utc>> {
    let lower = text.to_ascii_lowercase();
    let idx = lower.find("resets")?;
    let after = text[idx + "resets".len()..].trim_start();
    let after = after
        .strip_prefix("at ")
        .or_else(|| after.strip_prefix("AT "))
        .or_else(|| after.strip_prefix("At "))
        .unwrap_or(after)
        .trim_start();

    let (time_token, rest) = split_time_and_tz(after)?;
    let naive_time = parse_clock_time(&time_token)?;
    let tz: Tz = parse_optional_tz(rest).unwrap_or(chrono_tz::UTC);

    let now_local = now.with_timezone(&tz);
    let today = now_local.date_naive();
    let candidate = today.and_time(naive_time);
    let candidate_dt = resolve_local_datetime(tz, candidate)?;
    if candidate_dt > now {
        return Some(candidate_dt);
    }
    let tomorrow = today.succ_opt()?;
    resolve_local_datetime(tz, tomorrow.and_time(naive_time))
}

fn split_time_and_tz(s: &str) -> Option<(String, &str)> {
    let bytes = s.as_bytes();
    let mut end = 0usize;
    while end < bytes.len() && (bytes[end].is_ascii_digit() || bytes[end] == b':') {
        end += 1;
    }
    if end == 0 {
        return None;
    }
    let mut rest = s[end..].trim_start();
    let mut token = s[..end].to_string();
    let lower_rest = rest.to_ascii_lowercase();
    if lower_rest.starts_with("am") || lower_rest.starts_with("pm") {
        let suffix = &rest[..2];
        let next_char = rest[2..].chars().next();
        if next_char.is_none_or(|c| !c.is_ascii_alphabetic()) {
            token.push_str(suffix);
            rest = rest[2..].trim_start();
        }
    }
    Some((token, rest))
}

fn parse_clock_time(raw: &str) -> Option<NaiveTime> {
    let lower = raw.trim().to_ascii_lowercase();
    let (digits, meridiem) = if let Some(d) = lower.strip_suffix("am") {
        (d.trim(), Some(false))
    } else if let Some(d) = lower.strip_suffix("pm") {
        (d.trim(), Some(true))
    } else {
        (lower.as_str(), None)
    };
    let (h_str, m_str) = match digits.split_once(':') {
        Some((h, m)) => (h, m),
        None => (digits, "0"),
    };
    let mut hour: u32 = h_str.parse().ok()?;
    let minute: u32 = m_str.parse().ok()?;
    if minute >= 60 {
        return None;
    }
    match meridiem {
        Some(false) => {
            if hour == 0 || hour > 12 {
                return None;
            }
            if hour == 12 {
                hour = 0;
            }
        }
        Some(true) => {
            if hour == 0 || hour > 12 {
                return None;
            }
            if hour != 12 {
                hour += 12;
            }
        }
        None => {
            if hour >= 24 {
                return None;
            }
        }
    }
    NaiveTime::from_hms_opt(hour, minute, 0)
}

fn parse_optional_tz(rest: &str) -> Option<Tz> {
    let open = rest.find('(')?;
    let close = rest[open + 1..].find(')')?;
    let tz_name = rest[open + 1..open + 1 + close].trim();
    if tz_name.is_empty() {
        return None;
    }
    tz_name.parse::<Tz>().ok()
}

fn resolve_local_datetime(tz: Tz, naive: chrono::NaiveDateTime) -> Option<DateTime<Utc>> {
    match tz.from_local_datetime(&naive) {
        chrono::LocalResult::Single(dt) => Some(dt.with_timezone(&Utc)),
        chrono::LocalResult::Ambiguous(early, _) => Some(early.with_timezone(&Utc)),
        chrono::LocalResult::None => None,
    }
}

/// Format a UTC datetime as RFC3339 seconds (`YYYY-MM-DDTHH:MM:SSZ`).
pub fn format_rfc3339_secs(dt: DateTime<Utc>) -> String {
    dt.to_rfc3339_opts(SecondsFormat::Secs, true)
}

/// Build a [`QuotaBlockInfo`] from a detected error/refusal message and optional
/// cached usage snapshot.
pub fn build_quota_block_info(
    provider: UsageProviderId,
    raw_message: String,
    cached_usage: Option<&ProviderUsage>,
    model_hint: Option<&str>,
    now: DateTime<Utc>,
    auto_resume_at: Option<DateTime<Utc>>,
) -> QuotaBlockInfo {
    let exhausted = cached_usage.and_then(|u| find_exhausted_window(u, model_hint));
    let window_label = exhausted
        .map(|(_, win)| win.id.clone())
        .or_else(|| window_label_from_text(&raw_message));

    let cached_reset = exhausted
        .and_then(|(_, win)| win.resets_at.as_deref())
        .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
        .map(|dt| dt.with_timezone(&Utc))
        .filter(|dt| *dt > now);

    let resets_dt = cached_reset.or_else(|| extract_reset_at_from_text(&raw_message, now));
    let resume_dt = resets_dt.and_then(|r| compute_quota_resume_at(r, now));

    QuotaBlockInfo {
        provider: provider_slug(provider).to_string(),
        provider_label: provider_display_label(provider).to_string(),
        window_label,
        resets_at: resets_dt.map(format_rfc3339_secs),
        resume_at: resume_dt.map(format_rfc3339_secs),
        raw_message,
        hit_at: format_rfc3339_secs(now),
        auto_resume_scheduled: auto_resume_at.is_some(),
        auto_resume_at: auto_resume_at.map(format_rfc3339_secs),
    }
}

/// Return the soonest enabled `Quota reset follow-up` one-shot automation
/// timestamp for `bot_id`, if any.
pub(crate) fn find_matching_auto_resume(state: &AppState, bot_id: &str) -> Option<DateTime<Utc>> {
    let automations = state.db.list_automations_for_bot(bot_id).ok()?;
    automations
        .into_iter()
        .filter(|a| a.enabled && a.name.starts_with(QUOTA_RESUME_AUTOMATION_PREFIX))
        .filter_map(|a| {
            let Schedule::Once { at } = serde_json::from_str::<Schedule>(&a.schedule_json).ok()? else {
                return None;
            };
            DateTime::parse_from_rfc3339(&at)
                .ok()
                .map(|dt| dt.with_timezone(&Utc))
        })
        .min()
}

/// Find the owning bot (backing session or managed child) for `session_id`.
pub(crate) fn find_owning_bot(
    state: &AppState,
    session_id: SessionId,
) -> Option<crate::db_bots::BotRecord> {
    let bots = state.db.list_bots(None).ok()?;
    for bot in bots {
        let in_scope = if bot.session_id == session_id {
            true
        } else {
            state
                .db
                .list_bot_session_scope(&bot.session_id)
                .map(|rows| rows.iter().any(|s| s.id == session_id))
                .unwrap_or(false)
        };
        if in_scope {
            return Some(bot);
        }
    }
    None
}

/// Guarantee a one-shot wake-up automation is scheduled for the bot owning
/// `session_id` whenever `resume_at` is known — **regardless** of
/// `bot.quota_resume_enabled` (which only gates proactive 90% reminders).
#[allow(clippy::too_many_arguments)]
pub(crate) fn ensure_auto_resume_for_session(
    state: &AppState,
    session_id: SessionId,
    provider: UsageProviderId,
    group_label: &str,
    multi_group: bool,
    used_fraction: f64,
    resume_at: Option<DateTime<Utc>>,
    now: DateTime<Utc>,
) -> Option<DateTime<Utc>> {
    let bot = find_owning_bot(state, session_id)?;
    if let Some(resume_dt) = resume_at {
        return crate::bot_quota_resume::ensure_quota_wakeup_automation(
            state,
            &bot,
            provider,
            group_label,
            multi_group,
            used_fraction,
            resume_dt,
            now,
        );
    }
    find_matching_auto_resume(state, &bot.id)
}

/// Ensure a wake-up automation exists for an already-persisted [`QuotaBlockInfo`]
/// on `session_id` (used when queueing additional user follow-ups).
pub(crate) fn ensure_auto_resume_for_existing_block(
    state: &AppState,
    session_id: SessionId,
    info: &QuotaBlockInfo,
    now: DateTime<Utc>,
) -> Option<DateTime<Utc>> {
    let provider = parse_provider_slug(&info.provider)?;
    let resume_dt = info
        .resume_at
        .as_deref()
        .and_then(|raw| DateTime::parse_from_rfc3339(raw).ok())
        .map(|dt| dt.with_timezone(&Utc))
        .filter(|dt| *dt > now);
    ensure_auto_resume_for_session(state, session_id, provider, "All models", false, 1.0, resume_dt, now)
}

/// Pre-flight check on message dispatch: if `session_id`'s effective model
/// maps to a CLI provider whose cached quota snapshot is already exhausted
/// (`used_fraction >= 1.0` with a future `resets_at`), persist `quota_blocked`,
/// ensure the bot's wake-up automation exists, emit a single
/// `[[mahcode:quota-limit]]` card per quota window, and return the block info.
pub(crate) fn preflight_exhausted_provider(
    state: &AppState,
    session_id: SessionId,
    model: Option<&str>,
    now: DateTime<Utc>,
) -> Option<QuotaBlockInfo> {
    preflight_exhausted_provider_with_usage(
        state,
        session_id,
        model,
        now,
        |provider| read_cached_provider_usage(state, provider),
    )
}

pub(crate) fn preflight_exhausted_provider_with_usage(
    state: &AppState,
    session_id: SessionId,
    model: Option<&str>,
    now: DateTime<Utc>,
    usage_lookup: impl FnOnce(UsageProviderId) -> Option<ProviderUsage>,
) -> Option<QuotaBlockInfo> {
    let session = state.db.get_session(&session_id).ok().flatten()?;
    let explicit_model = model.map(str::trim).filter(|m| !m.is_empty());
    let effective_model = explicit_model.or(session.selected_model.as_deref());
    let last_engine = if explicit_model.is_some() {
        None
    } else {
        session.last_engine.as_deref()
    };
    let provider = model_to_provider(effective_model, last_engine)?;
    if !matches!(
        provider,
        UsageProviderId::Claude | UsageProviderId::Codex | UsageProviderId::Antigravity
    ) {
        return None;
    }
    let usage = usage_lookup(provider)?;
    let (group, window) = find_5h_window(&usage, effective_model)?;
    if !window.used_fraction.is_finite() || window.used_fraction < 1.0 {
        return None;
    }
    let resets_dt = window
        .resets_at
        .as_deref()
        .and_then(|raw| DateTime::parse_from_rfc3339(raw).ok())
        .map(|dt| dt.with_timezone(&Utc))
        .filter(|dt| *dt > now)?;
    let resume_dt = compute_quota_resume_at(resets_dt, now)?;
    let auto_resume_at = ensure_auto_resume_for_session(
        state,
        session_id,
        provider,
        &group.label,
        usage.groups.len() > 1,
        window.used_fraction,
        Some(resume_dt),
        now,
    );
    let raw_message = format!(
        "{} quota limit reached (resets at {})",
        provider_display_label(provider),
        format_rfc3339_secs(resets_dt)
    );
    let info = build_quota_block_info(
        provider,
        raw_message,
        Some(&usage),
        effective_model,
        now,
        auto_resume_at,
    );
    let same_window = session.quota_blocked.as_ref().is_some_and(|existing| {
        existing.provider == info.provider && existing.resets_at == info.resets_at
    });
    let _ = state.db.set_session_quota_blocked(&session_id, Some(&info));
    if !same_window {
        let marker = format_quota_limit_marker(&info);
        let card = mahcode_core::Message::assistant(session_id, &marker);
        if state.db.insert_message(&card).is_ok() {
            let _ = state.event_bus.publish(SystemEvent::TokenDelta {
                session_id,
                message_id: card.id,
                delta: marker,
            });
        }
    }
    Some(info)
}

/// Find the owning bot (backing session or managed child) for `session_id` and
/// return its soonest enabled `Quota reset follow-up` schedule timestamp.
#[cfg(test)]
#[allow(dead_code)]
pub(crate) fn auto_resume_for_session(state: &AppState, session_id: SessionId) -> Option<DateTime<Utc>> {
    let bot = find_owning_bot(state, session_id)?;
    find_matching_auto_resume(state, &bot.id)
}

/// Return `true` when `session_id` is a bot backing session with an enabled
/// `Quota reset follow-up` automation due within `within_secs` of `now`.
pub(crate) fn has_due_quota_resume_automation(
    state: &AppState,
    session_id: SessionId,
    within_secs: i64,
    now: DateTime<Utc>,
) -> bool {
    let Ok(bots) = state.db.list_bots(None) else {
        return false;
    };
    let horizon = now + chrono::Duration::seconds(within_secs);
    for bot in bots {
        if bot.session_id != session_id {
            continue;
        }
        if let Some(at) = find_matching_auto_resume(state, &bot.id)
            && at <= horizon
        {
            return true;
        }
    }
    false
}

/// Persist a structured quota-limit marker card in the session transcript.
/// If the latest assistant message contains only a raw quota refusal (no tools
/// or real prose), replaces its body in place; otherwise appends a new
/// assistant message so prior assistant prose is never overwritten.
pub(crate) fn persist_quota_limit_card(
    state: &AppState,
    session_id: SessionId,
    engine: ExternalEngineKind,
    marker: &str,
) {
    let last_assistant = state
        .db
        .list_messages(&session_id)
        .ok()
        .and_then(|mut msgs| {
            msgs.pop()
                .filter(|m| m.role == mahcode_core::Role::Assistant)
        });
    if let Some(last) = last_assistant
        && last.tool_calls.is_empty()
        && is_quota_refusal_only(engine, &last.content)
        && !last.content.trim().is_empty()
    {
        let mut updated = mahcode_core::Message::assistant(session_id, marker);
        updated.id = last.id;
        updated.created_at = last.created_at;
        updated.thinking = last.thinking;
        updated.token_usage = last.token_usage;
        let _ = state.db.upsert_message_body(&updated);
        let _ = state.event_bus.publish(SystemEvent::TokenDelta {
            session_id,
            message_id: updated.id,
            delta: String::new(),
        });
        return;
    }
    let card = mahcode_core::Message::assistant(session_id, marker);
    if state.db.insert_message(&card).is_ok() {
        let _ = state.event_bus.publish(SystemEvent::TokenDelta {
            session_id,
            message_id: card.id,
            delta: marker.to_string(),
        });
    }
}

/// Clear `quota_blocked` on `session_id` and broadcast `SessionStatusChanged`
/// when it was previously set.
pub(crate) fn clear_quota_blocked_and_publish(state: &AppState, session_id: SessionId) -> bool {
    let Ok(Some(session)) = state.db.get_session(&session_id) else {
        return false;
    };
    if session.quota_blocked.is_none() {
        return false;
    }
    if state.db.set_session_quota_blocked(&session_id, None).is_ok() {
        let _ = state.event_bus.publish(SystemEvent::SessionStatusChanged {
            session_id,
            status: session.status,
        });
        return true;
    }
    false
}

/// When switching a session's model to a different provider, clear any active
/// `quota_blocked` state and dispatch any `quota_reset` held messages on the
/// new provider.
pub(crate) fn handle_model_provider_switch(
    state: &AppState,
    session_id: SessionId,
    old_model: Option<&str>,
    old_engine: Option<&str>,
    new_model: &str,
) {
    if !is_different_provider(old_model, old_engine, Some(new_model)) {
        return;
    }
    let cleared = clear_quota_blocked_and_publish(state, session_id);
    if cleared {
        crate::held_messages::release_quota_held_if_any(state, session_id, Some(new_model.to_string()));
    }
}

/// Decide whether a persisted `QuotaBlockInfo` should clear on the periodic tick.
pub fn should_clear_on_tick(
    info: &QuotaBlockInfo,
    cached_usage: Option<&ProviderUsage>,
    model_hint: Option<&str>,
    now: DateTime<Utc>,
) -> bool {
    if let Some(resume_raw) = info.resume_at.as_deref()
        && let Ok(resume_dt) = DateTime::parse_from_rfc3339(resume_raw)
        && resume_dt.with_timezone(&Utc) <= now
    {
        return true;
    }
    if let Some(resets_raw) = info.resets_at.as_deref()
        && let Ok(resets_dt) = DateTime::parse_from_rfc3339(resets_raw)
        && resets_dt.with_timezone(&Utc) <= now
        && let Some(usage) = cached_usage
    {
        if let Some((_, win)) = find_5h_window(usage, model_hint) {
            return win.used_fraction.is_finite() && win.used_fraction < 1.0;
        }
    }
    false
}

/// Run one pass of the quota-release tick at `now`.
pub(crate) fn run_quota_release_tick(state: &AppState, now: DateTime<Utc>) {
    let blocked = match state.db.list_quota_blocked_sessions() {
        Ok(rows) => rows,
        Err(error) => {
            tracing::warn!(%error, "quota release tick: failed to list quota-blocked sessions");
            return;
        }
    };
    for (session_id, info) in blocked {
        let session = state.db.get_session(&session_id).ok().flatten();
        let model_hint = session.as_ref().and_then(|s| s.selected_model.as_deref());
        let provider = parse_provider_slug(&info.provider);
        let cached = provider.and_then(|p| read_cached_provider_usage(state, p));
        if !should_clear_on_tick(&info, cached.as_ref(), model_hint, now) {
            continue;
        }
        clear_quota_blocked_and_publish(state, session_id);
        if !has_due_quota_resume_automation(state, session_id, AUTOMATION_HANDOFF_GRACE_SECS, now) {
            crate::held_messages::release_quota_held_if_any(state, session_id, None);
        }
    }
}

fn parse_provider_slug(slug: &str) -> Option<UsageProviderId> {
    match slug {
        "claude" => Some(UsageProviderId::Claude),
        "codex" => Some(UsageProviderId::Codex),
        "antigravity" => Some(UsageProviderId::Antigravity),
        "opencode" | "opencode-go" => Some(UsageProviderId::OpenCodeGo),
        _ => None,
    }
}

/// Spawn the periodic quota-release tick; abort the handle on shutdown.
pub(crate) fn spawn_quota_release_tick(state: AppState) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(QUOTA_RELEASE_TICK_INTERVAL);
        loop {
            interval.tick().await;
            let state = state.clone();
            let _ = tokio::task::spawn_blocking(move || {
                run_quota_release_tick(&state, Utc::now());
            })
            .await;
        }
    })
}

#[cfg(test)]
#[path = "quota_block_tests.rs"]
mod tests;
