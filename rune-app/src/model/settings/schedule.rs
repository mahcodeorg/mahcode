//! Schedule builder and wire conversion, ported from `scheduleBuilder.ts` and
//! `BotSchedulesTab.tsx`.

use serde_json::{Value, json};

use crate::model::overview::types::Schedule;

pub const MIN_INTERVAL_SECONDS: u64 = 300;
pub const MAX_INTERVAL_SECONDS: u64 = 30 * 86_400;
pub const SCHEDULE_NAME_MAX: usize = 80;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ScheduleMode {
    Interval,
    #[default]
    Daily,
    Weekly,
    Monthly,
    Once,
    Cron,
}

impl ScheduleMode {
    pub const ALL: &'static [ScheduleMode] = &[
        ScheduleMode::Interval,
        ScheduleMode::Daily,
        ScheduleMode::Weekly,
        ScheduleMode::Monthly,
        ScheduleMode::Once,
        ScheduleMode::Cron,
    ];

    pub fn key(self) -> &'static str {
        match self {
            ScheduleMode::Interval => "interval",
            ScheduleMode::Daily => "daily",
            ScheduleMode::Weekly => "weekly",
            ScheduleMode::Monthly => "monthly",
            ScheduleMode::Once => "once",
            ScheduleMode::Cron => "cron",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            ScheduleMode::Interval => "Interval",
            ScheduleMode::Daily => "Daily",
            ScheduleMode::Weekly => "Weekly",
            ScheduleMode::Monthly => "Monthly",
            ScheduleMode::Once => "Once",
            ScheduleMode::Cron => "Custom cron",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum IntervalUnit {
    #[default]
    Minutes,
    Hours,
    Days,
}

impl IntervalUnit {
    pub const ALL: &'static [IntervalUnit] = &[
        IntervalUnit::Minutes,
        IntervalUnit::Hours,
        IntervalUnit::Days,
    ];

    pub fn key(self) -> &'static str {
        match self {
            IntervalUnit::Minutes => "minutes",
            IntervalUnit::Hours => "hours",
            IntervalUnit::Days => "days",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            IntervalUnit::Minutes => "Minutes",
            IntervalUnit::Hours => "Hours",
            IntervalUnit::Days => "Days",
        }
    }

    fn seconds(self) -> u64 {
        match self {
            IntervalUnit::Minutes => 60,
            IntervalUnit::Hours => 3600,
            IntervalUnit::Days => 86_400,
        }
    }
}

/// Editable schedule builder state.
#[derive(Clone, Debug, PartialEq)]
pub struct BuilderState {
    pub mode: ScheduleMode,
    pub timezone: String,
    pub every: String,
    pub unit: IntervalUnit,
    pub start_at: Option<String>,
    /// `HH:MM` for Daily / Weekly / Monthly.
    pub time: String,
    /// Weekdays 0=Sun..=6=Sat for Daily/Weekly.
    pub days: [bool; 7],
    pub weekday: usize,
    pub month_day: String,
    /// RFC 3339 or `YYYY-MM-DDTHH:MM` for Once.
    pub once_at: String,
    pub cron_expr: String,
}

impl Default for BuilderState {
    fn default() -> BuilderState {
        BuilderState {
            mode: ScheduleMode::Daily,
            timezone: "UTC".to_owned(),
            every: "30".to_owned(),
            unit: IntervalUnit::Minutes,
            start_at: None,
            time: "09:00".to_owned(),
            days: [false, true, true, true, true, true, false],
            weekday: 1,
            month_day: "1".to_owned(),
            once_at: "2026-01-01T09:00:00Z".to_owned(),
            cron_expr: "0 9 * * 1-5".to_owned(),
        }
    }
}

impl BuilderState {
    pub fn from_schedule(s: &Schedule) -> BuilderState {
        let mut st = BuilderState {
            timezone: if s.timezone.is_empty() {
                "UTC".to_owned()
            } else {
                s.timezone.clone()
            },
            ..BuilderState::default()
        };
        match s.kind.as_str() {
            "interval" => {
                st.mode = ScheduleMode::Interval;
                st.start_at = s.start_at.clone();
                let secs = s.every_seconds.max(MIN_INTERVAL_SECONDS);
                if secs.is_multiple_of(86_400) {
                    st.unit = IntervalUnit::Days;
                    st.every = (secs / 86_400).to_string();
                } else if secs.is_multiple_of(3600) {
                    st.unit = IntervalUnit::Hours;
                    st.every = (secs / 3600).to_string();
                } else {
                    st.unit = IntervalUnit::Minutes;
                    st.every = (secs / 60).to_string();
                }
            }
            "once" => {
                st.mode = ScheduleMode::Once;
                st.once_at = s.at.clone().unwrap_or_default();
            }
            _ => {
                st.mode = ScheduleMode::Cron;
                st.cron_expr = s.expr.clone();
            }
        }
        st
    }

    pub fn build(&self) -> Result<Value, String> {
        let tz = self.timezone.trim();
        let tz = if tz.is_empty() { "UTC" } else { tz };
        match self.mode {
            ScheduleMode::Interval => {
                let n: u64 = self
                    .every
                    .trim()
                    .parse()
                    .map_err(|_| "Enter a positive number for the interval.".to_owned())?;
                let secs = n.saturating_mul(self.unit.seconds());
                if secs < MIN_INTERVAL_SECONDS {
                    return Err("Interval must be at least 5 minutes.".to_owned());
                }
                if secs > MAX_INTERVAL_SECONDS {
                    return Err("Interval must be at most 30 days.".to_owned());
                }
                let mut obj = json!({
                    "type": "interval",
                    "every_seconds": secs,
                });
                if let Some(start) = &self.start_at {
                    obj["start_at"] = Value::String(start.clone());
                }
                Ok(obj)
            }
            ScheduleMode::Daily => {
                let (h, m) = parse_time(&self.time)?;
                let dow = days_to_cron(&self.days)?;
                Ok(json!({
                    "type": "cron",
                    "expr": format!("{m} {h} * * {dow}"),
                    "timezone": tz,
                }))
            }
            ScheduleMode::Weekly => {
                let (h, m) = parse_time(&self.time)?;
                let dow = self.weekday.min(6);
                Ok(json!({
                    "type": "cron",
                    "expr": format!("{m} {h} * * {dow}"),
                    "timezone": tz,
                }))
            }
            ScheduleMode::Monthly => {
                let (h, m) = parse_time(&self.time)?;
                let dom: u32 = self
                    .month_day
                    .trim()
                    .parse()
                    .ok()
                    .filter(|d| (1..=31).contains(d))
                    .ok_or_else(|| "Day of month must be 1–31.".to_owned())?;
                Ok(json!({
                    "type": "cron",
                    "expr": format!("{m} {h} {dom} * *"),
                    "timezone": tz,
                }))
            }
            ScheduleMode::Once => {
                let at = self.once_at.trim();
                if at.is_empty() {
                    return Err(
                        "Enter a date and time (RFC 3339, e.g. 2026-05-01T09:00:00Z).".to_owned(),
                    );
                }
                let normalized = if at.len() == 16 && at.contains('T') {
                    format!("{at}:00Z")
                } else {
                    at.to_owned()
                };
                Ok(json!({
                    "type": "once",
                    "at": normalized,
                }))
            }
            ScheduleMode::Cron => {
                let expr = self.cron_expr.trim();
                if expr.split_whitespace().count() != 5 {
                    return Err(
                        "Cron expression must have 5 fields (min hour dom mon dow).".to_owned()
                    );
                }
                Ok(json!({
                    "type": "cron",
                    "expr": expr,
                    "timezone": tz,
                }))
            }
        }
    }
}

pub fn parse_time(value: &str) -> Result<(u32, u32), String> {
    let trimmed = value.trim();
    let Some((h_s, m_s)) = trimmed.split_once(':') else {
        return Err("Time must be HH:MM.".to_owned());
    };
    let (Ok(h), Ok(m)) = (h_s.parse::<u32>(), m_s.parse::<u32>()) else {
        return Err("Time must be HH:MM.".to_owned());
    };
    if h > 23 || m > 59 {
        return Err("Time must be between 00:00 and 23:59.".to_owned());
    }
    Ok((h, m))
}

fn days_to_cron(days: &[bool; 7]) -> Result<String, String> {
    let picked: Vec<usize> = days
        .iter()
        .enumerate()
        .filter_map(|(i, on)| on.then_some(i))
        .collect();
    if picked.is_empty() {
        return Err("Pick at least one day.".to_owned());
    }
    if picked.len() == 7 {
        return Ok("*".to_owned());
    }
    Ok(picked
        .iter()
        .map(usize::to_string)
        .collect::<Vec<_>>()
        .join(","))
}

/// Concise technical summary badge for a schedule card.
pub fn schedule_detail(schedule: &Schedule) -> String {
    match schedule.kind.as_str() {
        "cron" => {
            if schedule.timezone.is_empty() {
                schedule.expr.clone()
            } else {
                format!("{} · {}", schedule.expr, schedule.timezone)
            }
        }
        "once" => format!("at {}", schedule.at.as_deref().unwrap_or("unscheduled")),
        _ => {
            let s = schedule.every_seconds;
            if s > 0 && s.is_multiple_of(86_400) {
                format!("every {}d", s / 86_400)
            } else if s > 0 && s.is_multiple_of(3600) {
                format!("every {}h", s / 3600)
            } else {
                format!("every {}m", (s as f64 / 60.0).round() as u64)
            }
        }
    }
}
