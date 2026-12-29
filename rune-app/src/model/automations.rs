//! Pure helpers for the Automations page: phase/stats/grouping, TTL validation/formatting,
//! relative/absolute run-time labels, and error messages, matching `frontend/src/lib/automations/`.

use chrono::{DateTime, Duration, Local, TimeZone};
use chrono_tz::Tz;

use crate::model::overview::types::Automation;
use crate::model::settings::types::Refusal;

pub const TTL_MIN_SECONDS: u64 = 300;
pub const TTL_MAX_SECONDS: u64 = 90 * 86_400;
pub const DEFAULT_TTL_SECONDS: u64 = 7 * 86_400;
pub const UPDATE_DAEMON_MESSAGE: &str = "Update the daemon to use automations";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TtlUnit {
    Minutes,
    Hours,
    Days,
}

impl TtlUnit {
    pub const ALL: &'static [TtlUnit] = &[TtlUnit::Minutes, TtlUnit::Hours, TtlUnit::Days];

    pub fn label(self) -> &'static str {
        match self {
            TtlUnit::Minutes => "minutes",
            TtlUnit::Hours => "hours",
            TtlUnit::Days => "days",
        }
    }

    pub fn seconds(self) -> u64 {
        match self {
            TtlUnit::Minutes => 60,
            TtlUnit::Hours => 3600,
            TtlUnit::Days => 86_400,
        }
    }
}

pub const TTL_PRESETS: &[(&str, u64)] = &[
    ("1 hour", 3600),
    ("6 hours", 6 * 3600),
    ("1 day", 86_400),
    ("7 days", 7 * 86_400),
    ("30 days", 30 * 86_400),
];

pub fn is_ttl_preset(seconds: u64) -> bool {
    TTL_PRESETS.iter().any(|(_, s)| *s == seconds)
}

pub fn validate_ttl(seconds: Option<u64>) -> Option<&'static str> {
    let Some(secs) = seconds else {
        return Some("Enter a duration");
    };
    if secs < TTL_MIN_SECONDS {
        return Some("The shortest auto-delete delay is 5 minutes");
    }
    if secs > TTL_MAX_SECONDS {
        return Some("The longest auto-delete delay is 90 days");
    }
    None
}

pub fn ttl_to_parts(seconds: u64) -> (u64, TtlUnit) {
    if seconds.is_multiple_of(86_400) {
        (seconds / 86_400, TtlUnit::Days)
    } else if seconds.is_multiple_of(3600) {
        (seconds / 3600, TtlUnit::Hours)
    } else {
        ((seconds + 30) / 60, TtlUnit::Minutes)
    }
}

pub fn parts_to_ttl(value: u64, unit: TtlUnit) -> u64 {
    value.saturating_mul(unit.seconds())
}

pub fn format_ttl(seconds: u64) -> String {
    let (value, unit) = ttl_to_parts(seconds);
    let label = unit.label();
    let singular = &label[..label.len() - 1];
    if value == 1 {
        format!("{value} {singular}")
    } else {
        format!("{value} {label}")
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AutomationPhase {
    Active,
    Paused,
    Completed,
}

impl AutomationPhase {
    pub fn title(self) -> &'static str {
        match self {
            AutomationPhase::Active => "Active",
            AutomationPhase::Paused => "Paused",
            AutomationPhase::Completed => "Completed",
        }
    }
}

pub fn is_completed_once(automation: &Automation) -> bool {
    automation.schedule.kind == "once"
        && !automation.enabled
        && automation.next_run_at.is_none()
        && automation.last_run.is_some()
}

pub fn automation_phase(automation: &Automation) -> AutomationPhase {
    if automation.enabled {
        AutomationPhase::Active
    } else if is_completed_once(automation) {
        AutomationPhase::Completed
    } else {
        AutomationPhase::Paused
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AutomationStats {
    pub active: usize,
    pub paused: usize,
    pub completed: usize,
    pub next_run_at: Option<String>,
    pub failed_recently: usize,
}

pub fn automation_stats(list: &[Automation], now_ms: i64) -> AutomationStats {
    const DAY_MS: i64 = 86_400_000;
    let mut stats = AutomationStats::default();
    let mut soonest = i64::MAX;
    for a in list {
        match automation_phase(a) {
            AutomationPhase::Active => stats.active += 1,
            AutomationPhase::Paused => stats.paused += 1,
            AutomationPhase::Completed => stats.completed += 1,
        }
        if a.enabled
            && let Some(next) = &a.next_run_at
            && let Ok(dt) = DateTime::parse_from_rfc3339(next)
        {
            let ms = dt.timestamp_millis();
            if ms < soonest {
                soonest = ms;
                stats.next_run_at = Some(next.clone());
            }
        }
        if let Some(last) = &a.last_run
            && last.status == "failed"
        {
            let stamp = last.finished_at.as_deref().unwrap_or(&last.started_at);
            if let Ok(dt) = DateTime::parse_from_rfc3339(stamp)
                && now_ms - dt.timestamp_millis() <= DAY_MS
            {
                stats.failed_recently += 1;
            }
        }
    }
    stats
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StatChip {
    pub key: &'static str,
    pub value: String,
    pub label: &'static str,
    pub value_first: bool,
    pub danger: bool,
}

pub fn stat_chips(stats: &AutomationStats, now_ms: i64) -> Vec<StatChip> {
    let mut chips = vec![
        StatChip {
            key: "active",
            value: stats.active.to_string(),
            label: "active",
            value_first: true,
            danger: false,
        },
        StatChip {
            key: "paused",
            value: stats.paused.to_string(),
            label: "paused",
            value_first: true,
            danger: false,
        },
    ];
    if stats.completed > 0 {
        chips.push(StatChip {
            key: "completed",
            value: stats.completed.to_string(),
            label: "completed",
            value_first: true,
            danger: false,
        });
    }
    if let Some(next) = &stats.next_run_at {
        chips.push(StatChip {
            key: "next",
            value: relative_until(next, now_ms),
            label: "Next run",
            value_first: false,
            danger: false,
        });
    }
    chips.push(StatChip {
        key: "failed",
        value: stats.failed_recently.to_string(),
        label: "failed in last 24h",
        value_first: true,
        danger: stats.failed_recently > 0,
    });
    chips
}

pub fn relative_until(iso: &str, now_ms: i64) -> String {
    let Ok(dt) = DateTime::parse_from_rfc3339(iso) else {
        return String::new();
    };
    let diff = dt.timestamp_millis() - now_ms;
    let abs = diff.abs();
    let minutes = (abs + 30_000) / 60_000;
    if minutes < 1 {
        return "now".to_owned();
    }
    let span = if minutes < 60 {
        format!("{minutes} min")
    } else if minutes < 24 * 60 {
        let h = minutes / 60;
        let m = minutes % 60;
        if m > 0 {
            format!("{h} h {m} min")
        } else {
            format!("{h} h")
        }
    } else {
        let days = (abs + 43_200_000) / 86_400_000;
        if days == 1 {
            "1 day".to_owned()
        } else {
            format!("{days} days")
        }
    };
    if diff > 0 {
        format!("in {span}")
    } else {
        format!("{span} ago")
    }
}

pub fn relative_ago(iso: &str, now_ms: i64) -> String {
    let Ok(dt) = DateTime::parse_from_rfc3339(iso) else {
        return String::new();
    };
    let secs = ((now_ms - dt.timestamp_millis()).max(0)) / 1000;
    if secs < 60 {
        "just now".to_owned()
    } else if secs < 3600 {
        format!("{}m ago", secs / 60)
    } else if secs < 86_400 {
        format!("{}h ago", secs / 3600)
    } else {
        format!("{}d ago", secs / 86_400)
    }
}

fn format_in_zone<TzT: TimeZone>(
    dt: DateTime<chrono::FixedOffset>,
    tz: &TzT,
    now_ms: i64,
) -> (String, String)
where
    TzT::Offset: std::fmt::Display,
{
    let local_dt = dt.with_timezone(tz);
    let now_dt = DateTime::from_timestamp_millis(now_ms)
        .unwrap_or_else(chrono::Utc::now)
        .with_timezone(tz);
    let time = local_dt.format("%H:%M").to_string();
    let today = now_dt.date_naive();
    let tomorrow = (now_dt + Duration::days(1)).date_naive();
    let date = local_dt.date_naive();
    let abs = if date == today {
        format!("Today {time}")
    } else if date == tomorrow {
        format!("Tomorrow {time}")
    } else {
        let diff = dt.timestamp_millis() - now_ms;
        if diff > 0 && diff < 6 * 86_400_000 {
            format!("{} {time}", local_dt.format("%a"))
        } else {
            format!("{} {time}", local_dt.format("%b %-d"))
        }
    };
    let full = format!("{}, {time}", local_dt.format("%a, %b %-d"));
    (abs, full)
}

pub fn absolute_run_time(iso: &str, now_ms: i64, zone: Option<&str>) -> String {
    let Ok(dt) = DateTime::parse_from_rfc3339(iso) else {
        return String::new();
    };
    if let Some(z) = zone.and_then(|s| s.parse::<Tz>().ok()) {
        format_in_zone(dt, &z, now_ms).0
    } else {
        format_in_zone(dt, &Local, now_ms).0
    }
}

pub fn format_run_date_time(iso: &str, zone: Option<&str>) -> String {
    let Ok(dt) = DateTime::parse_from_rfc3339(iso) else {
        return iso.to_owned();
    };
    if let Some(z) = zone.and_then(|s| s.parse::<Tz>().ok()) {
        dt.with_timezone(&z).format("%a, %b %-d, %H:%M").to_string()
    } else {
        dt.with_timezone(&Local)
            .format("%a, %b %-d, %H:%M")
            .to_string()
    }
}

pub fn schedule_status_text(automation: &Automation, now_ms: i64) -> String {
    match automation_phase(automation) {
        AutomationPhase::Completed => {
            let started = automation
                .last_run
                .as_ref()
                .map_or("", |r| r.started_at.as_str());
            format!("Completed · ran {}", format_run_date_time(started, None))
        }
        AutomationPhase::Paused => "Paused · turn on to resume".to_owned(),
        AutomationPhase::Active => {
            let Some(next) = &automation.next_run_at else {
                return "No upcoming runs".to_owned();
            };
            let rel = relative_until(next, now_ms);
            let abs = absolute_run_time(next, now_ms, None);
            if rel.is_empty() || abs.is_empty() {
                "No upcoming runs".to_owned()
            } else {
                format!("Next run: {rel} ({abs})")
            }
        }
    }
}

pub fn run_status_label(status: &str) -> &str {
    match status {
        "succeeded" => "Succeeded",
        "failed" => "Failed",
        "running" => "Running",
        "skipped" => "Skipped",
        other => other,
    }
}

pub fn last_run_text(automation: &Automation, now_ms: i64) -> Option<String> {
    let run = automation.last_run.as_ref()?;
    let label = run_status_label(&run.status);
    if run.status == "running" {
        Some(format!(
            "Running · started {}",
            relative_ago(&run.started_at, now_ms)
        ))
    } else {
        Some(format!(
            "Last run {} · {label}",
            relative_ago(&run.started_at, now_ms)
        ))
    }
}

pub fn run_duration(started_at: &str, finished_at: Option<&str>) -> String {
    let Some(finished) = finished_at else {
        return String::new();
    };
    let (Ok(start), Ok(end)) = (
        DateTime::parse_from_rfc3339(started_at),
        DateTime::parse_from_rfc3339(finished),
    ) else {
        return String::new();
    };
    let secs = (end.timestamp_millis() - start.timestamp_millis()) / 1000;
    if secs < 0 {
        return String::new();
    }
    if secs < 60 {
        format!("{secs}s")
    } else if secs < 3600 {
        format!("{}m {:02}s", secs / 60, secs % 60)
    } else {
        format!("{}h {:02}m", secs / 3600, (secs % 3600) / 60)
    }
}

pub fn is_unsupported(err: &Refusal) -> bool {
    err.status == 404 || err.status == 405
}

pub fn error_message(err: &Refusal) -> String {
    if err.status == 404 {
        "This automation no longer exists".to_owned()
    } else {
        err.message.clone()
    }
}

/// Unique projects present in `list`, in sorted order by name.
pub fn automation_projects(list: &[Automation]) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    for a in list {
        if !a.project_id.is_empty() && !out.iter().any(|(id, _)| id == &a.project_id) {
            let name = if a.project_name.is_empty() {
                a.project_id.clone()
            } else {
                a.project_name.clone()
            };
            out.push((a.project_id.clone(), name));
        }
    }
    out.sort_by_key(|a| a.1.to_lowercase());
    out
}
