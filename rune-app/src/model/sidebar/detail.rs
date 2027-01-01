//! Facts shown in a session's sidebar detail card.

use chrono::{DateTime, Local, Utc};

use super::time::parse_timestamp_ms;
use crate::model::overview::types::Session;
use crate::model::telemetry::relative_time_with_date;

#[derive(Debug, PartialEq, Eq)]
pub struct Fact {
    pub label: &'static str,
    pub value: String,
    pub hint: Option<String>,
}

impl Fact {
    fn new(label: &'static str, value: impl Into<String>) -> Self {
        Self {
            label,
            value: value.into(),
            hint: None,
        }
    }

    fn timestamp(label: &'static str, stamp: DateTime<Utc>, now: i64) -> Self {
        let local = stamp.with_timezone(&Local);
        Self {
            label,
            value: local.format("%b %-d, %Y, %I:%M %p").to_string(),
            hint: Some(relative_time_with_date(
                stamp.timestamp_millis(),
                now,
                || local.format("%b %-d").to_string(),
            )),
        }
    }
}

fn span(seconds: i64) -> String {
    let minutes = seconds / 60;
    let hours = minutes / 60;
    let days = hours / 24;
    match (days, hours, minutes) {
        (0, 0, 0) => format!("{seconds}s"),
        (0, 0, _) => format!("{minutes}m"),
        (0, _, _) if minutes % 60 == 0 => format!("{hours}h"),
        (0, _, _) => format!("{hours}h {}m", minutes % 60),
        (_, _, _) if hours % 24 == 0 => format!("{days}d"),
        _ => format!("{days}d {}h", hours % 24),
    }
}

pub(crate) fn grouped(value: u64) -> String {
    let digits = value.to_string();
    let mut formatted = String::new();
    for (index, digit) in digits.bytes().enumerate() {
        if index != 0 && (digits.len() - index).is_multiple_of(3) {
            formatted.push(',');
        }
        formatted.push(char::from(digit));
    }
    formatted
}

fn directory(path: &str) -> String {
    let count = path.chars().count();
    if count <= 30 {
        return path.to_owned();
    }
    path.chars()
        .take(11)
        .chain(['…'])
        .chain(path.chars().skip(count - 18))
        .collect()
}

pub fn facts(session: &Session, now: i64) -> Vec<Fact> {
    let stamp = |iso| DateTime::from_timestamp_millis(parse_timestamp_ms(iso)?);
    let created = stamp(Some(session.created_at.as_str()));
    let last = stamp(session.last_message_at.as_deref());
    let mut rows = Vec::new();
    if let Some(created) = created {
        rows.push(Fact::timestamp("Created", created, now));
    }
    rows.push(last.map_or_else(
        || Fact::new("Last message", "None yet"),
        |stamp| Fact::timestamp("Last message", stamp, now),
    ));
    if let Some(created) = created {
        let running = session.running();
        let end = last
            .filter(|_| !running)
            .map_or(now, |stamp| stamp.timestamp_millis());
        rows.push(Fact {
            label: "Lifetime",
            value: span(end.saturating_sub(created.timestamp_millis()).max(0) / 1000),
            hint: running.then(|| "and counting".to_owned()),
        });
    }
    if let Some(count) = session.message_count {
        rows.push(Fact::new("Messages", grouped(count)));
    }
    if let Some(path) = session
        .working_dir
        .as_deref()
        .filter(|path| !path.is_empty())
    {
        rows.push(Fact::new("Directory", directory(path)));
    }
    if let Some(seconds) = session.ttl_seconds.filter(|&seconds| seconds > 0) {
        rows.push(Fact::new(
            "Auto-delete",
            format!(
                "after {} idle",
                span(i64::try_from(seconds).unwrap_or(i64::MAX))
            ),
        ));
    }
    for (label, id) in [
        ("Parent", &session.parent_session_id),
        ("Automation", &session.automation_id),
    ] {
        if let Some(id) = id.as_deref().filter(|id| !id.is_empty()) {
            rows.push(Fact::new(label, id.chars().take(8).collect::<String>()));
        }
    }
    rows
}
