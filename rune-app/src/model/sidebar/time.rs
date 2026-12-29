//! Relative time formatting for sidebar bot, session and worktree rows.

use chrono::{DateTime, Utc};

pub fn now_ms() -> i64 {
    Utc::now().timestamp_millis()
}

pub fn parse_timestamp_ms(iso: Option<&str>) -> Option<i64> {
    let raw = iso?.trim();
    if raw.is_empty() {
        return None;
    }
    if let Ok(dt) = DateTime::parse_from_rfc3339(raw) {
        return Some(dt.timestamp_millis());
    }
    raw.parse::<i64>().ok()
}

/// `just now`, `5m ago`, `23h ago`, `5 days ago`, `2 months ago`, `1 year ago`.
pub fn format_ago_ms(then_ms: i64, now_ms: i64) -> String {
    let diff_sec = ((now_ms - then_ms) / 1000).max(0);
    if diff_sec < 60 {
        return "just now".to_owned();
    }
    let mins = diff_sec / 60;
    if mins < 60 {
        return format!("{mins}m ago");
    }
    let hours = mins / 60;
    if hours < 24 {
        return format!("{hours}h ago");
    }
    let days = hours / 24;
    if days < 30 {
        return if days == 1 {
            "1 day ago".to_owned()
        } else {
            format!("{days} days ago")
        };
    }
    let months = days / 30;
    if months < 12 {
        return if months == 1 {
            "1 month ago".to_owned()
        } else {
            format!("{months} months ago")
        };
    }
    let years = days / 365;
    if years <= 1 {
        "1 year ago".to_owned()
    } else {
        format!("{years} years ago")
    }
}

pub fn format_ago(iso: Option<&str>, now_ms: i64) -> String {
    parse_timestamp_ms(iso)
        .map(|ms| format_ago_ms(ms, now_ms))
        .unwrap_or_default()
}

/// `format_ago` cut to fit a session row: `now`, `5m`, `13h`, `2d`, `3mo`, `1y`.
pub fn short_ago(ago: &str) -> String {
    if ago == "just now" {
        return "now".to_owned();
    }
    let s = ago.replace(" ago", "");
    for (suffix, short) in [
        (" days", "d"),
        (" day", "d"),
        (" months", "mo"),
        (" month", "mo"),
        (" years", "y"),
        (" year", "y"),
    ] {
        if let Some(stem) = s.strip_suffix(suffix) {
            return format!("{stem}{short}");
        }
    }
    s
}
