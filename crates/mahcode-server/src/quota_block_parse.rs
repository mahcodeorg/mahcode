//! Text-parsing helpers for quota-limit detection and reset-time extraction.

use chrono::{DateTime, Duration, NaiveTime, TimeZone, Utc};
use chrono_tz::Tz;

use crate::dispatch_external::ExternalEngineKind;

/// Maximum character count for a message to be considered a raw refusal.
const MAX_REFUSAL_CHARS: usize = 500;
/// Maximum line count for a message to be considered a raw refusal.
const MAX_REFUSAL_LINES: usize = 4;

/// Detect a quota-limit refusal message in assistant final text / stderr.
///
/// Requires short refusal-shaped text (`<= 500` chars, `<= 4` lines) and
/// specific refusal phrases so normal assistant prose mentioning `"429"` or
/// `"rate limit"` is never misclassified.
pub fn detect_quota_refusal(engine: ExternalEngineKind, text: &str) -> Option<String> {
    let trimmed = text.trim();
    if trimmed.is_empty()
        || trimmed.chars().count() > MAX_REFUSAL_CHARS
        || trimmed.lines().count() > MAX_REFUSAL_LINES
    {
        return None;
    }
    let lower = trimmed.to_ascii_lowercase();
    let has_codex_prefix = lower.starts_with("> codex:");
    let lower_body = lower.strip_prefix("> codex:").unwrap_or(&lower).trim_start();

    let matched = match engine {
        ExternalEngineKind::ClaudeCode => is_claude_quota_text(lower_body),
        ExternalEngineKind::Antigravity => is_antigravity_quota_text(lower_body),
        ExternalEngineKind::Codex => is_codex_quota_text(lower_body, has_codex_prefix),
    };
    matched.then(|| trimmed.to_string())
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

fn is_claude_quota_text(lower: &str) -> bool {
    let body = strip_error_prefix(lower);
    body.starts_with("rate_limit_error")
        || hit_your_limit_phrase_at_start(body)
        || body.starts_with("you've hit your usage limit")
        || body.starts_with("you have hit your usage limit")
}

fn is_antigravity_quota_text(lower: &str) -> bool {
    let body = strip_error_prefix(lower);
    if body.starts_with("individual quota reached") || body.starts_with("resource_exhausted") {
        return true;
    }
    body.starts_with("agy_error")
        && (body.contains("quota")
            || has_word_429(body)
            || body.contains("exhausted")
            || body.contains("limit"))
}

fn is_codex_quota_text(lower: &str, has_codex_prefix: bool) -> bool {
    let body = strip_error_prefix(lower);
    if hit_your_limit_phrase_at_start(body) {
        return true;
    }
    if has_codex_prefix
        && (body.contains("usage limit")
            || body.contains("quota")
            || body.contains("resource_exhausted")
            || body.contains("rate_limit_error")
            || has_word_429(body))
    {
        return true;
    }
    [
        "you've hit your usage limit",
        "you have hit your usage limit",
        "usage limit",
        "rate_limit_error",
        "too many requests",
        "429 too many requests",
        "http 429",
        "resource_exhausted",
        "individual quota reached",
        "quota exceeded",
        "quota reached",
    ]
    .iter()
    .any(|marker| body.starts_with(marker))
}

/// Returns `true` when `"429"` appears as a standalone token (not adjacent to
/// ASCII alphanumeric characters, so `"4290"` or `"id429"` do not match).
pub(crate) fn has_word_429(lower: &str) -> bool {
    let bytes = lower.as_bytes();
    let needle = b"429";
    let mut start = 0usize;
    while let Some(pos) = lower[start..].find("429") {
        let abs = start + pos;
        let before_ok = abs == 0 || !bytes[abs - 1].is_ascii_alphanumeric();
        let after = abs + needle.len();
        let after_ok = after == bytes.len() || !bytes[after].is_ascii_alphanumeric();
        if before_ok && after_ok {
            return true;
        }
        start = abs + needle.len();
    }
    false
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
    .any(|prefix| {
        lower.starts_with(prefix)
            || lower.contains("rate_limit_error")
            || lower.contains("turn.failed")
    }) || serde_json::from_str::<serde_json::Value>(trimmed)
        .ok()
        .is_some_and(|value| {
            value.get("error").is_some_and(|error| !error.is_null())
                || ["type", "event"].iter().any(|key| {
                    matches!(
                        value.get(key).and_then(|v| v.as_str()),
                        Some("error" | "turn.failed")
                    )
                })
        });
    let quota = [
        "resource_exhausted",
        "individual quota reached",
        "usage limit",
        "rate limit",
        "rate_limit_error",
        "too many requests",
        "quota",
    ]
    .iter()
    .any(|marker| lower.contains(marker))
        || has_word_429(&lower)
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
    detect_quota_refusal(engine, trimmed).is_some() || detect_fatal_quota_line(trimmed).is_some()
}

/// Extract a window label (`"5h"`, `"weekly"`, etc.) from free-form refusal text.
pub fn window_label_from_text(text: &str) -> Option<String> {
    let lower = text.to_ascii_lowercase();
    if lower.contains("5-hour")
        || lower.contains("5 hour")
        || lower.contains("5h ")
        || lower.contains("5h limit")
    {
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

/// Parse a reset timestamp from provider error text:
/// 1. Relative durations via `mahcode_agent::quota_window::parse_reset_duration`
/// 2. Clock time + optional IANA timezone, e.g. `resets 5:20pm (Europe/Helsinki)`
///    or `resets 17:20 (UTC)` (iterating all occurrences of `"resets"` and
///    picking the next future occurrence after `now`).
pub fn extract_reset_at_from_text(text: &str, now: DateTime<Utc>) -> Option<DateTime<Utc>> {
    if let Some(dur) = mahcode_agent::quota_window::parse_reset_duration(text) {
        let secs = dur.as_secs().min(i64::MAX as u64) as i64;
        if secs > 0 {
            return Some(now + Duration::seconds(secs));
        }
    }
    parse_clock_reset(text, now)
}

fn parse_clock_reset(text: &str, now: DateTime<Utc>) -> Option<DateTime<Utc>> {
    let lower = text.to_ascii_lowercase();
    let mut offset = 0usize;
    while let Some(rel) = lower[offset..].find("resets") {
        let idx = offset + rel;
        let after = text[idx + "resets".len()..].trim_start();
        let after = after
            .strip_prefix("at ")
            .or_else(|| after.strip_prefix("AT "))
            .or_else(|| after.strip_prefix("At "))
            .unwrap_or(after)
            .trim_start();

        if let Some((time_token, rest)) = split_time_and_tz(after)
            && let Some(naive_time) = parse_clock_time(&time_token)
        {
            let tz: Tz = parse_optional_tz(rest).unwrap_or(chrono_tz::UTC);
            let now_local = now.with_timezone(&tz);
            let today = now_local.date_naive();
            if let Some(candidate_dt) = resolve_local_datetime(tz, today.and_time(naive_time))
                && candidate_dt > now
            {
                return Some(candidate_dt);
            }
            if let Some(tomorrow) = today.succ_opt()
                && let Some(next_dt) = resolve_local_datetime(tz, tomorrow.and_time(naive_time))
            {
                return Some(next_dt);
            }
        }
        offset = idx + "resets".len();
    }
    None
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

/// Resolve a local wall-clock time in `tz`, advancing 1 hour on DST
/// spring-forward gaps (`LocalResult::None`).
fn resolve_local_datetime(tz: Tz, naive: chrono::NaiveDateTime) -> Option<DateTime<Utc>> {
    match tz.from_local_datetime(&naive) {
        chrono::LocalResult::Single(dt) => Some(dt.with_timezone(&Utc)),
        chrono::LocalResult::Ambiguous(early, _) => Some(early.with_timezone(&Utc)),
        chrono::LocalResult::None => {
            let shifted = naive + Duration::hours(1);
            match tz.from_local_datetime(&shifted) {
                chrono::LocalResult::Single(dt) => Some(dt.with_timezone(&Utc)),
                chrono::LocalResult::Ambiguous(early, _) => Some(early.with_timezone(&Utc)),
                chrono::LocalResult::None => None,
            }
        }
    }
}
