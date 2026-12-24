//! Automation schedules: JSON model, validation, next-run computation.
//!
//! A schedule is a tagged union (`{"type": "cron" | "interval" | "once", ..}`).
//! Cron expressions are standard 5-field patterns evaluated in an IANA time
//! zone with [`croner`] (DST-correct: a fixed time inside a spring-forward gap
//! runs right after the gap, a fixed time inside a fall-back overlap runs
//! once). Intervals are anchored on `start_at`, or on the Unix epoch when it
//! is omitted, so `every_seconds: 3600` fires on the hour (UTC).
//! English descriptions live in [`crate::automation_describe`].

use std::str::FromStr;

use chrono::{DateTime, FixedOffset, NaiveDate, TimeZone, Utc};
use chrono_tz::Tz;
use croner::Cron;
use croner::parser::{CronParser, Seconds, Year};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Shortest accepted interval (5 minutes).
pub const MIN_INTERVAL_SECONDS: i64 = 300;
/// Longest accepted interval (366 days).
pub const MAX_INTERVAL_SECONDS: i64 = 366 * 24 * 60 * 60;
const MAX_EXPR_CHARS: usize = 200;

/// When an automation fires. Serialized exactly as accepted by the API.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum Schedule {
    /// Standard 5-field cron expression (or `@hourly`, `@daily`, `@weekly`,
    /// `@monthly`, `@yearly`) evaluated in `timezone`.
    Cron {
        expr: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        timezone: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        active_from: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        active_until: Option<String>,
    },
    /// Fixed interval of at least [`MIN_INTERVAL_SECONDS`].
    Interval {
        every_seconds: i64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        start_at: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        active_from: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        active_until: Option<String>,
    },
    /// A single run at an absolute time; the automation is removed once it ran.
    Once { at: String },
}

/// Evaluation form of the schedule kind.
#[derive(Clone, Debug)]
pub(crate) enum CompiledKind {
    Cron { cron: Box<Cron>, tz: Tz, expr: String },
    Interval { every: i64, anchor: i64, start_at: Option<String> },
    Once { at: DateTime<FixedOffset> },
}

/// A validated schedule ready for next-run computation.
#[derive(Clone, Debug)]
pub struct CompiledSchedule {
    pub(crate) kind: CompiledKind,
    /// First instant (inclusive) at which runs may happen.
    pub(crate) active_from: Option<DateTime<Utc>>,
    /// Last instant (inclusive) at which runs may happen.
    pub(crate) active_until: Option<DateTime<Utc>>,
    pub(crate) active_from_raw: Option<String>,
    pub(crate) active_until_raw: Option<String>,
}

/// The daemon's local IANA zone, or `UTC` when it cannot be detected.
pub fn local_timezone() -> String {
    iana_time_zone::get_timezone()
        .ok()
        .filter(|zone| zone.parse::<Tz>().is_ok())
        .unwrap_or_else(|| "UTC".to_string())
}

impl Schedule {
    /// Parse a schedule from JSON with a human-readable error.
    pub fn from_json(value: &Value) -> Result<Self, String> {
        if !value.is_object() {
            return Err(
                "schedule must be an object such as {\"type\":\"cron\",\"expr\":\"0 9 * * 1-5\"}"
                    .into(),
            );
        }
        serde_json::from_value(value.clone()).map_err(|error| format!("schedule: {error}"))
    }

    /// Fill defaults that must not change later (the cron time zone).
    pub fn normalized(self) -> Self {
        match self {
            Self::Cron { expr, timezone, active_from, active_until } => Self::Cron {
                expr: expr.trim().to_string(),
                timezone: Some(
                    timezone
                        .map(|zone| zone.trim().to_string())
                        .filter(|zone| !zone.is_empty())
                        .unwrap_or_else(local_timezone),
                ),
                active_from,
                active_until,
            },
            other => other,
        }
    }

    /// Validate the shape and compile; does not reject past `once` times.
    pub fn compile(&self) -> Result<CompiledSchedule, String> {
        match self {
            Self::Cron { expr, timezone, active_from, active_until } => {
                let zone = timezone.clone().unwrap_or_else(local_timezone);
                let tz = Tz::from_str(zone.trim()).map_err(|_| {
                    format!("unknown time zone `{zone}`; use an IANA name such as Europe/Helsinki or UTC")
                })?;
                let cron = parse_cron(expr)?;
                let (from, until) = window(active_from, active_until, tz)?;
                Ok(CompiledSchedule {
                    kind: CompiledKind::Cron { cron: Box::new(cron), tz, expr: expr.trim().to_string() },
                    active_from: from,
                    active_until: until,
                    active_from_raw: active_from.clone(),
                    active_until_raw: active_until.clone(),
                })
            }
            Self::Interval { every_seconds, start_at, active_from, active_until } => {
                if *every_seconds < MIN_INTERVAL_SECONDS {
                    return Err(format!(
                        "every_seconds must be at least {MIN_INTERVAL_SECONDS} (5 minutes), got {every_seconds}"
                    ));
                }
                if *every_seconds > MAX_INTERVAL_SECONDS {
                    return Err(format!(
                        "every_seconds must be at most {MAX_INTERVAL_SECONDS} (366 days), got {every_seconds}"
                    ));
                }
                let anchor = match start_at {
                    Some(raw) => parse_instant(raw, "start_at")?.timestamp(),
                    None => 0,
                };
                let tz = Tz::from_str(&local_timezone()).unwrap_or(Tz::UTC);
                let (from, until) = window(active_from, active_until, tz)?;
                Ok(CompiledSchedule {
                    kind: CompiledKind::Interval { every: *every_seconds, anchor, start_at: start_at.clone() },
                    active_from: from,
                    active_until: until,
                    active_from_raw: active_from.clone(),
                    active_until_raw: active_until.clone(),
                })
            }
            Self::Once { at } => Ok(CompiledSchedule {
                kind: CompiledKind::Once { at: parse_instant(at, "at")? },
                active_from: None,
                active_until: None,
                active_from_raw: None,
                active_until_raw: None,
            }),
        }
    }

    /// Validate for a new or changed schedule: also rejects a `once` time in
    /// the past and any schedule without a future run.
    pub fn validate_new(&self, now: DateTime<Utc>) -> Result<CompiledSchedule, String> {
        let compiled = self.compile()?;
        if let CompiledKind::Once { at } = &compiled.kind
            && at.with_timezone(&Utc) <= now
        {
            return Err(format!("once.at {} is in the past", at.to_rfc3339()));
        }
        if compiled.next_after(now).is_none() {
            return Err("schedule has no future runs (check active_until and the expression)".into());
        }
        Ok(compiled)
    }
}

impl CompiledSchedule {
    /// The first run strictly after `after`, or `None` when no run remains.
    pub fn next_after(&self, after: DateTime<Utc>) -> Option<DateTime<Utc>> {
        let next = match &self.kind {
            CompiledKind::Once { at } => {
                let at = at.with_timezone(&Utc);
                (at > after).then_some(at)?
            }
            CompiledKind::Interval { every, anchor, .. } => {
                let mut lower = after.timestamp();
                if let Some(from) = self.active_from {
                    lower = lower.max(from.timestamp() - 1);
                }
                let next = if lower < *anchor {
                    *anchor
                } else {
                    anchor + ((lower - anchor) / every + 1) * every
                };
                DateTime::from_timestamp(next, 0)?
            }
            CompiledKind::Cron { cron, tz, .. } => {
                let (start, inclusive) = match self.active_from {
                    Some(from) if from > after => (from, true),
                    _ => (after, false),
                };
                cron.find_next_occurrence(&start.with_timezone(tz), inclusive)
                    .ok()?
                    .with_timezone(&Utc)
            }
        };
        match self.active_until {
            Some(until) if next > until => None,
            _ => Some(next),
        }
    }

    /// Up to `count` upcoming runs strictly after `after`.
    pub fn next_runs(&self, after: DateTime<Utc>, count: usize) -> Vec<DateTime<Utc>> {
        let mut runs = Vec::with_capacity(count);
        let mut cursor = after;
        while runs.len() < count {
            let Some(next) = self.next_after(cursor) else { break };
            runs.push(next);
            cursor = next;
        }
        runs
    }

    /// Whether this is a one-shot schedule.
    pub fn is_once(&self) -> bool {
        matches!(self.kind, CompiledKind::Once { .. })
    }
}

fn parse_cron(expr: &str) -> Result<Cron, String> {
    let expr = expr.trim();
    if expr.is_empty() {
        return Err("cron expr must not be empty".into());
    }
    if expr.chars().count() > MAX_EXPR_CHARS {
        return Err(format!("cron expr must not exceed {MAX_EXPR_CHARS} characters"));
    }
    let expanded = if expr.eq_ignore_ascii_case("@midnight") { "0 0 * * *" } else { expr };
    if !expanded.starts_with('@') {
        let fields = expanded.split_whitespace().count();
        if fields != 5 {
            return Err(format!(
                "cron expr must have exactly 5 fields (minute hour day-of-month month day-of-week), got {fields}: `{expr}`"
            ));
        }
    }
    CronParser::builder()
        .seconds(Seconds::Disallowed)
        .year(Year::Disallowed)
        .build()
        .parse(expanded)
        .map_err(|error| format!("invalid cron expr `{expr}`: {error}"))
}

/// Parse an RFC 3339 instant that carries an explicit UTC offset.
pub(crate) fn parse_instant(raw: &str, field: &str) -> Result<DateTime<FixedOffset>, String> {
    DateTime::parse_from_rfc3339(raw.trim()).map_err(|_| {
        format!(
            "{field} must be an ISO 8601 date-time with a UTC offset, e.g. 2026-11-20T09:00:00+02:00 or 2026-11-20T07:00:00Z (got `{raw}`)"
        )
    })
}

/// `(active_from, active_until)` as UTC instants.
type Window = (Option<DateTime<Utc>>, Option<DateTime<Utc>>);

/// Parse `active_from`/`active_until`: a date (`YYYY-MM-DD`, whole day in
/// `tz`, `until` inclusive) or a full date-time with offset.
fn window(
    from: &Option<String>,
    until: &Option<String>,
    tz: Tz,
) -> Result<Window, String> {
    let from = from.as_deref().map(|raw| bound(raw, "active_from", tz, false)).transpose()?;
    let until = until.as_deref().map(|raw| bound(raw, "active_until", tz, true)).transpose()?;
    if let (Some(start), Some(end)) = (from, until)
        && start > end
    {
        return Err("active_from must be before active_until".into());
    }
    Ok((from, until))
}

fn bound(raw: &str, field: &str, tz: Tz, end_of_day: bool) -> Result<DateTime<Utc>, String> {
    let raw = raw.trim();
    if let Ok(date) = NaiveDate::parse_from_str(raw, "%Y-%m-%d") {
        let day = if end_of_day { date.succ_opt().unwrap_or(date) } else { date };
        let midnight = day.and_hms_opt(0, 0, 0).expect("midnight is valid");
        let local = tz
            .from_local_datetime(&midnight)
            .earliest()
            .map(|value| value.with_timezone(&Utc))
            .unwrap_or_else(|| Utc.from_utc_datetime(&midnight));
        return Ok(if end_of_day { local - chrono::Duration::seconds(1) } else { local });
    }
    DateTime::parse_from_rfc3339(raw)
        .map(|value| value.with_timezone(&Utc))
        .map_err(|_| {
            format!("{field} must be a date (YYYY-MM-DD) or an ISO 8601 date-time with offset (got `{raw}`)")
        })
}

#[cfg(test)]
#[path = "automation_schedule_tests.rs"]
mod tests;
