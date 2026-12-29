//! The schedule builder, ported from the web's `scheduleBuilder.ts`, `scheduleParse.ts` and
//! `days.ts`: what the editor shows, to the daemon's schedule and back.

use chrono::{DateTime, Duration, Local, NaiveDate, Utc};
use serde_json::{Map, Value, json};

use super::zoned;
use crate::model::overview::types::Schedule;

pub const MIN_INTERVAL_SECONDS: u64 = 300;
pub const MAX_INTERVAL_SECONDS: u64 = 30 * 86_400;
pub const SCHEDULE_NAME_MAX: usize = 120;
pub const MAX_TIMES: usize = 12;
/// Minute steps cron can repeat evenly every hour.
const CRON_MINUTE_STEPS: [u64; 7] = [5, 6, 10, 12, 15, 20, 30];
/// Day chips, Monday first, as cron numbers (0 is Sunday).
pub const DAY_ORDER: [usize; 7] = [1, 2, 3, 4, 5, 6, 0];
pub const DAY_SHORT: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];

pub type Days = [bool; 7];
const ALL_DAYS: Days = [true; 7];
const WEEKDAYS: Days = [false, true, true, true, true, true, false];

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

    pub fn label(self) -> &'static str {
        match self {
            IntervalUnit::Minutes => "minutes",
            IntervalUnit::Hours => "hours",
            IntervalUnit::Days => "days",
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

/// Everything the editor holds about when a schedule runs.
#[derive(Clone, Debug, PartialEq)]
pub struct BuilderState {
    pub mode: ScheduleMode,
    pub timezone: String,
    pub every: String,
    pub unit: IntervalUnit,
    pub window_enabled: bool,
    /// First hour of the active window, 0–23.
    pub window_start: u32,
    /// End of the active window, 1–24, not included.
    pub window_end: u32,
    pub interval_days: Days,
    /// An interval's anchor, kept as the daemon sent it.
    pub start_at: Option<String>,
    /// `HH:MM`, for Daily.
    pub times: Vec<String>,
    pub days: Days,
    pub weekday: usize,
    pub month_day: String,
    /// `HH:MM`, for Weekly and Monthly.
    pub time: String,
    /// `YYYY-MM-DDTHH:MM` on the clock in `timezone`, for Once.
    pub once_at: String,
    pub cron_expr: String,
    /// `YYYY-MM-DD` bounds, inclusive. No field shows them; an edit keeps them.
    pub active_from: String,
    pub active_until: String,
}

impl BuilderState {
    /// A new schedule: daily at 09:00 on weekdays, in `timezone`; Once is tomorrow morning.
    pub fn new(timezone: &str, now: DateTime<Local>) -> BuilderState {
        let tomorrow = (now + Duration::days(1)).format("%Y-%m-%d");
        BuilderState {
            mode: ScheduleMode::Daily,
            timezone: timezone.to_owned(),
            every: "30".to_owned(),
            unit: IntervalUnit::Minutes,
            window_enabled: false,
            window_start: 9,
            window_end: 17,
            interval_days: ALL_DAYS,
            start_at: None,
            times: vec!["09:00".to_owned()],
            days: WEEKDAYS,
            weekday: 1,
            month_day: "1".to_owned(),
            time: "09:00".to_owned(),
            once_at: format!("{tomorrow}T09:00"),
            cron_expr: "0 9 * * 1-5".to_owned(),
            active_from: String::new(),
            active_until: String::new(),
        }
    }

    /// An existing schedule. A cron expression the builder cannot show opens as custom cron.
    pub fn from_schedule(s: &Schedule, local: &str, now: DateTime<Local>) -> BuilderState {
        let mut st = BuilderState::new(local, now);
        if s.kind == "once" {
            st.mode = ScheduleMode::Once;
            let wall = zoned::utc_to_wall(s.at.as_deref().unwrap_or_default(), local);
            if !wall.is_empty() {
                st.once_at = wall;
            }
            return st;
        }
        if s.kind == "cron" && !s.timezone.is_empty() {
            st.timezone = s.timezone.clone();
        }
        st.active_from = date_in(s.active_from.as_deref(), &st.timezone, false);
        st.active_until = date_in(s.active_until.as_deref(), &st.timezone, true);
        if s.kind == "interval" {
            let secs = s.every_seconds;
            let (unit, every) = if secs.is_multiple_of(86_400) {
                (IntervalUnit::Days, secs / 86_400)
            } else if secs.is_multiple_of(3600) {
                (IntervalUnit::Hours, secs / 3600)
            } else {
                (IntervalUnit::Minutes, (secs + 30) / 60)
            };
            st.mode = ScheduleMode::Interval;
            st.unit = unit;
            st.every = every.to_string();
            st.start_at = s.start_at.clone();
        } else {
            st.cron_expr = s.expr.clone();
            if !st.read_cron(&s.expr) {
                st.mode = ScheduleMode::Cron;
            }
        }
        st
    }

    /// Fills the fields from a cron expression the builder can produce; false for any other.
    fn read_cron(&mut self, expr: &str) -> bool {
        let fields: Vec<&str> = expr.split_whitespace().collect();
        let [m, h, dom, mon, dow] = fields[..] else {
            return false;
        };
        if mon != "*" {
            return false;
        }
        let days = cron_to_days(dow);

        if let Some(step) = m.strip_prefix("*/") {
            let (Some(days), "*") = (days, dom) else {
                return false;
            };
            let Some(every) = number(step, 5, 59).filter(|e| 60 % e == 0) else {
                return false;
            };
            if h == "*" {
                // Unrestricted `*/N * * * *` is aligned to the clock; an interval is not.
                if days == ALL_DAYS {
                    return false;
                }
                self.window_enabled = false;
            } else {
                let Some((start, end, 1)) = hour_window(h) else {
                    return false;
                };
                (self.window_enabled, self.window_start, self.window_end) = (true, start, end);
            }
            self.mode = ScheduleMode::Interval;
            self.unit = IntervalUnit::Minutes;
            self.every = every.to_string();
            self.interval_days = days;
            return true;
        }

        let (Some(minute), Some(days)) = (number(m, 0, 59), days) else {
            return false;
        };
        if minute == 0 && dom == "*" {
            if h == "*" || h.starts_with("*/") {
                let every = match h.strip_prefix("*/") {
                    Some(step) => number(step, 1, 23),
                    None => Some(1),
                };
                let Some(every) = every.filter(|e| 24 % e == 0 && days != ALL_DAYS) else {
                    return false;
                };
                self.mode = ScheduleMode::Interval;
                self.unit = IntervalUnit::Hours;
                self.every = every.to_string();
                self.window_enabled = false;
                self.interval_days = days;
                return true;
            }
            if h.contains('-') {
                let Some((start, end, step)) = hour_window(h) else {
                    return false;
                };
                self.mode = ScheduleMode::Interval;
                self.unit = IntervalUnit::Hours;
                self.every = step.to_string();
                (self.window_enabled, self.window_start, self.window_end) = (true, start, end);
                self.interval_days = days;
                return true;
            }
        }

        let Some(mut hours) = h
            .split(',')
            .map(|part| number(part, 0, 23))
            .collect::<Option<Vec<_>>>()
        else {
            return false;
        };
        hours.sort_unstable();
        hours.dedup();
        let at = |hour: &u64| format!("{hour:02}:{minute:02}");
        let picked: Vec<usize> = (0..7).filter(|&d| days[d]).collect();
        if dom != "*" {
            let Some(month_day) = number(dom, 1, 31) else {
                return false;
            };
            if dow != "*" || hours.len() != 1 {
                return false;
            }
            self.mode = ScheduleMode::Monthly;
            self.month_day = month_day.to_string();
            self.time = at(&hours[0]);
        } else if hours.len() == 1 && picked.len() == 1 {
            self.mode = ScheduleMode::Weekly;
            self.weekday = picked[0];
            self.time = at(&hours[0]);
        } else {
            self.mode = ScheduleMode::Daily;
            self.times = hours.iter().map(at).collect();
            self.days = days;
        }
        true
    }

    pub fn interval_seconds(&self) -> Option<u64> {
        let every: f64 = self.every.trim().parse().ok()?;
        (every.is_finite() && every > 0.0)
            .then(|| (every.round() as u64).saturating_mul(self.unit.seconds()))
    }

    /// The daemon's schedule, or what is wrong, in the web's words.
    pub fn build(&self) -> Result<Value, String> {
        if !zoned::is_valid(&self.timezone) {
            return fail("Unknown time zone");
        }
        if self.mode == ScheduleMode::Once {
            return match zoned::wall_to_utc(&self.once_at, &self.timezone) {
                Some(at) if self.once_at.contains('T') => {
                    Ok(json!({ "type": "once", "at": zoned::iso(at) }))
                }
                _ => fail("Pick a date and time"),
            };
        }
        let bounds = self.bounds()?;
        let expr = match self.mode {
            ScheduleMode::Interval => {
                let Some(seconds) = self.interval_seconds() else {
                    return fail("Enter how often to run");
                };
                if seconds < MIN_INTERVAL_SECONDS {
                    return fail("The shortest interval is 5 minutes");
                }
                if seconds > MAX_INTERVAL_SECONDS {
                    return fail("The longest interval is 30 days");
                }
                if self.interval_days == [false; 7] {
                    return fail("Pick at least one day");
                }
                if !self.window_enabled && self.interval_days == ALL_DAYS {
                    let mut out = bounds;
                    out.insert("type".into(), "interval".into());
                    out.insert("every_seconds".into(), seconds.into());
                    if let Some(start) = &self.start_at {
                        out.insert("start_at".into(), start.clone().into());
                    }
                    return Ok(Value::Object(out));
                }
                self.interval_cron(seconds)?
            }
            ScheduleMode::Cron => {
                let fields: Vec<&str> = self.cron_expr.split_whitespace().collect();
                if fields.len() != 5 {
                    return fail("Cron needs 5 fields: minute hour day-of-month month day-of-week");
                }
                fields.join(" ")
            }
            _ => self.calendar_cron()?,
        };
        let mut out = bounds;
        out.insert("type".into(), "cron".into());
        out.insert("expr".into(), expr.into());
        out.insert("timezone".into(), self.timezone.clone().into());
        Ok(Value::Object(out))
    }

    fn bounds(&self) -> Result<Map<String, Value>, String> {
        let mut out = Map::new();
        let mut from = None;
        if !self.active_from.is_empty() {
            let Some(at) = zoned::wall_to_utc(&self.active_from, &self.timezone) else {
                return fail("Invalid start date");
            };
            from = Some(at);
            out.insert("active_from".into(), zoned::iso(at).into());
        }
        if !self.active_until.is_empty() {
            let Some(end) = self.end_of(&self.active_until) else {
                return fail("Invalid end date");
            };
            if from.is_some_and(|from| end <= from) {
                return fail("The end date must be on or after the start date");
            }
            out.insert("active_until".into(), zoned::iso(end).into());
        }
        Ok(out)
    }

    /// An inclusive end date is active until the start of the following day.
    fn end_of(&self, date: &str) -> Option<DateTime<Utc>> {
        let next = NaiveDate::parse_from_str(date, "%Y-%m-%d")
            .ok()?
            .succ_opt()?;
        zoned::wall_to_utc(&next.format("%Y-%m-%d").to_string(), &self.timezone)
    }

    fn interval_cron(&self, seconds: u64) -> Result<String, String> {
        let dow = days_to_cron(&self.interval_days);
        let minutes = seconds / 60;
        let mut hours = "*".to_owned();
        if self.window_enabled {
            let (start, end) = (self.window_start, self.window_end);
            if start > 23 || !(1..=24).contains(&end) || end <= start {
                return fail("Active hours must end after they start (same day)");
            }
            hours = if end - 1 == start {
                start.to_string()
            } else {
                format!("{start}-{}", end - 1)
            };
        }
        if minutes < 60 {
            if !CRON_MINUTE_STEPS.contains(&minutes) {
                return fail(
                    "With active hours or days, use 5, 6, 10, 12, 15, 20 or 30 minutes, or whole hours",
                );
            }
            return Ok(format!("*/{minutes} {hours} * * {dow}"));
        }
        if !minutes.is_multiple_of(60) {
            return fail(
                "With active hours or days, use minutes that divide an hour, or whole hours",
            );
        }
        let step = minutes / 60;
        if step > 23 {
            return fail("With active hours or days, the interval must be under 24 hours");
        }
        if !self.window_enabled {
            if !24_u64.is_multiple_of(step) {
                return fail(
                    "Without active hours, use an hour step that divides 24 (1, 2, 3, 4, 6, 8, 12)",
                );
            }
            let every = if step == 1 {
                "*".to_owned()
            } else {
                format!("*/{step}")
            };
            return Ok(format!("0 {every} * * {dow}"));
        }
        // A one-hour window has a single run at its start; the step does not matter.
        Ok(if step == 1 || !hours.contains('-') {
            format!("0 {hours} * * {dow}")
        } else {
            format!("0 {hours}/{step} * * {dow}")
        })
    }

    fn calendar_cron(&self) -> Result<String, String> {
        if self.mode == ScheduleMode::Daily {
            if self.times.is_empty() {
                return fail("Add at least one time");
            }
            let Some(times) = self
                .times
                .iter()
                .map(|t| parse_time(t))
                .collect::<Option<Vec<_>>>()
            else {
                return fail("Times must look like 09:00");
            };
            let minute = times[0].1;
            if times.iter().any(|t| t.1 != minute) {
                return fail("All times must share the same minutes (e.g. 09:00 and 17:00)");
            }
            if self.days == [false; 7] {
                return fail("Pick at least one day");
            }
            let mut hours: Vec<u32> = times.iter().map(|t| t.0).collect();
            hours.sort_unstable();
            hours.dedup();
            let hours: Vec<String> = hours.iter().map(u32::to_string).collect();
            return Ok(format!(
                "{minute} {} * * {}",
                hours.join(","),
                days_to_cron(&self.days)
            ));
        }
        let Some((hour, minute)) = parse_time(&self.time) else {
            return fail("Time must look like 09:00");
        };
        if self.mode == ScheduleMode::Weekly {
            return Ok(format!("{minute} {hour} * * {}", self.weekday.min(6)));
        }
        match self.month_day.trim().parse::<u32>() {
            Ok(day) if (1..=31).contains(&day) => Ok(format!("{minute} {hour} {day} * *")),
            _ => fail("Day of month must be 1–31"),
        }
    }

    /// A note about a valid schedule.
    pub fn warning(&self) -> Option<String> {
        let day: u32 = self.month_day.trim().parse().ok()?;
        (self.mode == ScheduleMode::Monthly && (29..=31).contains(&day))
            .then(|| format!("Months without day {day} are skipped."))
    }

    /// Which run times an interval with active hours produces.
    pub fn window_summary(&self) -> Option<String> {
        if self.mode != ScheduleMode::Interval || !self.window_enabled {
            return None;
        }
        let step = self.interval_seconds()? / 60;
        let (start, end) = (u64::from(self.window_start), u64::from(self.window_end));
        if step == 0 || end <= start {
            return None;
        }
        let runs: Vec<u64> = if step < 60 {
            (start..end)
                .flat_map(|h| (0..60).step_by(step as usize).map(move |m| h * 60 + m))
                .collect()
        } else {
            (start * 60..end * 60).step_by(step as usize).collect()
        };
        let clock = |m: &u64| format!("{:02}:{:02}", m / 60, m % 60);
        let list = if runs.len() <= 6 {
            let all: Vec<String> = runs.iter().map(clock).collect();
            format!("Runs at {}", all.join(", "))
        } else {
            format!(
                "First run {}, last run {}",
                clock(&runs[0]),
                clock(&runs[runs.len() - 1])
            )
        };
        let days = if self.interval_days == ALL_DAYS {
            String::new()
        } else {
            format!(" · {}", describe_days(&self.interval_days))
        };
        Some(format!(
            "{list} — {} run{} a day; nothing starts at {}{days}",
            runs.len(),
            if runs.len() == 1 { "" } else { "s" },
            clock(&(end * 60)),
        ))
    }
}

fn fail<T>(message: &str) -> Result<T, String> {
    Err(message.to_owned())
}

/// `H:MM` or `HH:MM`.
pub fn parse_time(value: &str) -> Option<(u32, u32)> {
    let (h, m) = value.trim().split_once(':')?;
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    if !digits(h) || !digits(m) || h.len() > 2 || m.len() != 2 {
        return None;
    }
    let (h, m) = (h.parse().ok()?, m.parse().ok()?);
    (h <= 23 && m <= 59).then_some((h, m))
}

/// A sensible next time to add: one hour after the last, the same minutes.
pub fn next_time(times: &[String]) -> String {
    let (hour, minute) = times.last().and_then(|t| parse_time(t)).unwrap_or((9, 0));
    format!("{:02}:{minute:02}", (hour + 1) % 24)
}

fn number(field: &str, min: u64, max: u64) -> Option<u64> {
    if field.is_empty() || field.len() > 2 || !field.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    field.parse().ok().filter(|n| (min..=max).contains(n))
}

/// `a`, `a-b` or `a-b/n` as the window `[start, end)` and its step.
fn hour_window(field: &str) -> Option<(u32, u32, u64)> {
    let (range, step) = match field.split_once('/') {
        Some((range, step)) => (range, Some(number(step, 1, 23)?)),
        None => (field, None),
    };
    let (start, last) = match range.split_once('-') {
        Some((a, b)) => (number(a, 0, 23)?, number(b, 0, 23)?),
        None if step.is_some() => return None,
        None => {
            let a = number(range, 0, 23)?;
            (a, a)
        }
    };
    (last >= start).then(|| (start as u32, last as u32 + 1, step.unwrap_or(1)))
}

/// `*`, ranges for runs of three days or more, else a list.
pub fn days_to_cron(days: &Days) -> String {
    let picked: Vec<usize> = (0..7).filter(|&d| days[d]).collect();
    if picked.len() == 7 {
        return "*".to_owned();
    }
    let mut parts = Vec::new();
    let mut i = 0;
    while i < picked.len() {
        let mut j = i;
        while j + 1 < picked.len() && picked[j + 1] == picked[j] + 1 {
            j += 1;
        }
        if j - i >= 2 {
            parts.push(format!("{}-{}", picked[i], picked[j]));
        } else {
            parts.extend(picked[i..=j].iter().map(usize::to_string));
        }
        i = j + 1;
    }
    parts.join(",")
}

/// A numeric day-of-week field; `None` for names, steps and the like.
pub fn cron_to_days(field: &str) -> Option<Days> {
    if field == "*" {
        return Some(ALL_DAYS);
    }
    let digit = |s: &str| (s.len() == 1).then(|| number(s, 0, 7)).flatten();
    let mut days = [false; 7];
    for token in field.split(',') {
        let (from, to) = match token.split_once('-') {
            Some((a, b)) => (digit(a)?, digit(b)?),
            None => (digit(token)?, digit(token)?),
        };
        if to < from {
            return None;
        }
        for day in from..=to {
            days[(day % 7) as usize] = true;
        }
    }
    Some(days)
}

fn describe_days(days: &Days) -> String {
    match *days {
        ALL_DAYS => "Every day".to_owned(),
        WEEKDAYS => "Weekdays".to_owned(),
        [true, false, false, false, false, false, true] => "Weekends".to_owned(),
        _ => DAY_ORDER
            .iter()
            .filter(|&&d| days[d])
            .map(|&d| DAY_SHORT[d])
            .collect::<Vec<_>>()
            .join(", "),
    }
}

/// The calendar day of a bound, in `zone`. An exclusive end at midnight is the day before.
fn date_in(stamp: Option<&str>, zone: &str, end: bool) -> String {
    let Some(at) = stamp.and_then(|s| DateTime::parse_from_rfc3339(s).ok()) else {
        return String::new();
    };
    let at = if end { at - Duration::minutes(1) } else { at };
    let wall = zoned::utc_to_wall(&at.to_rfc3339(), zone);
    wall.get(..10).unwrap_or_default().to_owned()
}

/// The pill on a schedule's card: cron and zone, the interval, or the one time.
pub fn schedule_detail(schedule: &Schedule, date: impl Fn(&str) -> String) -> String {
    match schedule.kind.as_str() {
        "cron" if schedule.timezone.is_empty() => schedule.expr.clone(),
        "cron" => format!("{} · {}", schedule.expr, schedule.timezone),
        "once" => format!(
            "at {}",
            schedule.at.as_deref().map_or("unscheduled".into(), date)
        ),
        _ => {
            let s = schedule.every_seconds;
            let span = if s.is_multiple_of(86_400) {
                format!("every {}d", s / 86_400)
            } else if s.is_multiple_of(3600) {
                format!("every {}h", s / 3600)
            } else {
                format!("every {}m", (s + 30) / 60)
            };
            match &schedule.start_at {
                Some(start) => format!("{span} · starts {}", date(start)),
                None => span,
            }
        }
    }
}

/// The daemon's description with any timestamp in it written as `date` writes it.
pub fn readable_description(description: &str, date: impl Fn(&str) -> String) -> String {
    let mut out = Vec::new();
    for word in description.split(' ') {
        let stamp = word.trim_matches(|c: char| !c.is_ascii_alphanumeric());
        if DateTime::parse_from_rfc3339(stamp).is_ok() {
            out.push(word.replace(stamp, &date(stamp)));
        } else {
            out.push(word.to_owned());
        }
    }
    out.join(" ")
}
