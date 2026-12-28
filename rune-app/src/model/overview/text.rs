//! The words and numbers the overview shows, as the web app writes them.

use chrono::{DateTime, Local, TimeZone, Utc};

use super::types::{McpServer, Model, Schedule, UtilityModels};

pub fn parse_time(stamp: &str) -> Option<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(stamp)
        .ok()
        .map(|t| t.with_timezone(&Utc))
}

pub fn from_ms(ms: i64) -> Option<DateTime<Utc>> {
    Utc.timestamp_millis_opt(ms).single()
}

pub fn token_count(tokens: u64) -> String {
    if tokens >= 1_000_000 {
        format!("{:.1}M", tokens as f64 / 1_000_000.0)
    } else if tokens >= 1_000 {
        format!("{}k", (tokens as f64 / 1_000.0).round())
    } else {
        tokens.to_string()
    }
}

pub fn plural(n: u64, word: &str) -> String {
    format!("{n} {word}{}", if n == 1 { "" } else { "s" })
}

/// "just now", "5m ago", "3h ago", "2d ago", then the date.
pub fn ago(then: DateTime<Utc>, now: DateTime<Utc>) -> String {
    let seconds = (now - then).num_seconds().max(0) as f64;
    if seconds < 45.0 {
        return "just now".to_owned();
    }
    let minutes = (seconds / 60.0).round();
    if minutes < 60.0 {
        return format!("{minutes}m ago");
    }
    let hours = (minutes / 60.0).round();
    if hours < 24.0 {
        return format!("{hours}h ago");
    }
    let days = (hours / 24.0).round();
    if days < 7.0 {
        return format!("{days}d ago");
    }
    then.with_timezone(&Local).format("%b %-d").to_string()
}

/// "Dec 29, 23:10", local time.
pub fn date_time(at: DateTime<Utc>) -> String {
    at.with_timezone(&Local).format("%b %-d, %H:%M").to_string()
}

/// "15:20" today, "Dec 22, 15:20" before.
pub fn change_time(at: DateTime<Utc>, now: DateTime<Utc>) -> String {
    let (at, now) = (at.with_timezone(&Local), now.with_timezone(&Local));
    if at.date_naive() == now.date_naive() {
        at.format("%H:%M").to_string()
    } else {
        at.format("%b %-d, %H:%M").to_string()
    }
}

/// Time until `at`: "5d 17h", "1h 38m", "12m", "<1m" or "now".
pub fn duration_left(at: DateTime<Utc>, now: DateTime<Utc>) -> String {
    let seconds = (at - now).num_seconds();
    if at <= now {
        return "now".to_owned();
    }
    if seconds < 60 {
        return "<1m".to_owned();
    }
    let minutes = seconds / 60;
    let (days, hours, rest) = (minutes / 1440, (minutes % 1440) / 60, minutes % 60);
    match (days, hours) {
        (0, 0) => format!("{rest}m"),
        (0, h) if rest == 0 => format!("{h}h"),
        (0, h) => format!("{h}h {rest}m"),
        (d, 0) => format!("{d}d"),
        (d, h) => format!("{d}d {h}h"),
    }
}

/// How old a cached quota is.
pub fn cache_age(fetched: DateTime<Utc>, now: DateTime<Utc>) -> String {
    let minutes = (now - fetched).num_minutes().max(0);
    match minutes {
        0 => "<1m ago".to_owned(),
        1..60 => format!("{minutes}m ago"),
        60..1440 => format!("{}h ago", minutes / 60),
        _ => format!("{}d ago", minutes / 1440),
    }
}

/// The short technical form of a schedule: cron and zone, the interval, or the one time.
pub fn schedule_detail(schedule: &Schedule) -> String {
    let when = |stamp: &str| parse_time(stamp).map_or_else(|| stamp.to_owned(), date_time);
    match schedule.kind.as_str() {
        "cron" if schedule.timezone.is_empty() => schedule.expr.clone(),
        "cron" => format!("{} · {}", schedule.expr, schedule.timezone),
        "once" => schedule
            .at
            .as_deref()
            .map_or_else(|| "once".to_owned(), |at| format!("at {}", when(at))),
        _ => {
            let s = schedule.every_seconds;
            let span = if s > 0 && s.is_multiple_of(86_400) {
                format!("every {}d", s / 86_400)
            } else if s > 0 && s.is_multiple_of(3600) {
                format!("every {}h", s / 3600)
            } else {
                format!("every {}m", (s as f64 / 60.0).round())
            };
            match schedule.start_at.as_deref() {
                Some(start) => format!("{span} · starts {}", when(start)),
                None => span,
            }
        }
    }
}

/// The daemon's description with its ISO times written as local ones.
pub fn schedule_words(description: &str) -> String {
    description
        .split(' ')
        .map(|word| {
            let bare = word.trim_end_matches([',', '.', ')']);
            match parse_time(bare) {
                Some(at) => format!("{}{}", date_time(at), &word[bare.len()..]),
                None => word.to_owned(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum McpKind {
    Connected,
    Connecting,
    Idle,
    Blocked,
    Failed,
    Disabled,
}

impl McpKind {
    pub fn label(self) -> &'static str {
        match self {
            McpKind::Connected => "Connected",
            McpKind::Connecting => "Connecting",
            McpKind::Idle => "Not started",
            McpKind::Blocked => "Blocked until the project is trusted",
            McpKind::Failed => "Failed",
            McpKind::Disabled => "Disabled",
        }
    }
}

/// The daemon's free-text status as a state and the short word beside the name.
pub fn mcp_state(server: &McpServer) -> (McpKind, String) {
    let lower = server.status.trim().to_lowercase();
    if lower.starts_with("connected") {
        let tools = lower
            .split_once("discovered ")
            .and_then(|(_, rest)| rest.split_whitespace().next()?.parse::<u64>().ok());
        let meta = tools.map_or_else(|| "connected".to_owned(), |n| plural(n, "tool"));
        return (McpKind::Connected, meta);
    }
    let (kind, meta) = if lower == "not started" || lower == "idle" {
        (McpKind::Idle, "not started")
    } else if lower.starts_with("blocked") {
        (McpKind::Blocked, "needs trust")
    } else if lower.starts_with("shadowed") {
        (McpKind::Disabled, "shadowed")
    } else if lower.starts_with("skipped") {
        let here = lower.contains("this mahcode daemon");
        (
            McpKind::Disabled,
            if here { "this daemon" } else { "skipped" },
        )
    } else if lower == "disabled" || lower.contains("discovery is disabled") {
        (McpKind::Disabled, "disabled")
    } else if lower.starts_with("connecting") {
        (McpKind::Connecting, "connecting")
    } else {
        (McpKind::Failed, "failed")
    };
    (kind, meta.to_owned())
}

/// A model's name as the web shows it, without the provider prefix.
pub fn model_name(id: &str, models: &[Model]) -> String {
    let base = id.split('#').next().unwrap_or(id);
    let known = |wanted: &str| {
        models
            .iter()
            .find(|m| m.id == wanted && m.name != m.id && !m.name.is_empty())
    };
    if let Some(model) = known(id).or_else(|| known(base)) {
        return model.name.clone();
    }
    base.split_once('/')
        .map_or(base, |(_, rest)| rest)
        .to_owned()
}

/// "General utility model (name)".
pub fn utility_line(section: &str, saved: Option<&UtilityModels>, models: &[Model]) -> String {
    let private = section == "private";
    let label = if private { "Private" } else { "General" };
    let id = saved.and_then(|s| if private { &s.private } else { &s.general }.as_deref());
    let name = match (id, saved) {
        (Some(id), _) => model_name(id, models),
        (None, Some(s)) if !private && !s.general_off => "your default model".to_owned(),
        (None, Some(_)) => "not set".to_owned(),
        (None, None) => "…".to_owned(),
    };
    format!("{label} utility model ({name})")
}
