//! English descriptions of automation schedules, e.g.
//! "Every 30 minutes, 09:00–16:30, Monday to Friday (Europe/Helsinki)".
//!
//! Common cron shapes get a hand-written phrase; anything else falls back to
//! croner's generic description.

use chrono::{DateTime, FixedOffset};
use chrono_tz::Tz;

use crate::automation_schedule::{CompiledKind, CompiledSchedule};

const DAYS: [&str; 7] = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];
const MONTHS: [&str; 12] = [
    "January", "February", "March", "April", "May", "June", "July", "August", "September",
    "October", "November", "December",
];

impl CompiledSchedule {
    /// Human-readable English description.
    pub fn describe(&self) -> String {
        let base = match &self.kind {
            CompiledKind::Once { at } => {
                let tz = crate::automation_schedule::local_timezone().parse::<Tz>().unwrap_or(Tz::UTC);
                describe_once(at, tz)
            }
            CompiledKind::Interval { every, start_at, .. } => {
                let mut text = format!("Every {}", duration_phrase(*every));
                if let Some(start) = start_at {
                    text.push_str(&format!(", starting {start}"));
                }
                text
            }
            CompiledKind::Cron { cron, tz, expr } => {
                let phrase = describe_cron(expr).unwrap_or_else(|| {
                    let generic = cron.describe();
                    if generic.trim().is_empty() { format!("Cron `{expr}`") } else { generic.trim_end_matches('.').to_string() }
                });
                format!("{phrase} ({})", tz.name())
            }
        };
        match (&self.active_from_raw, &self.active_until_raw) {
            (Some(from), Some(until)) => format!("{base}, from {from} until {until}"),
            (Some(from), None) => format!("{base}, from {from}"),
            (None, Some(until)) => format!("{base}, until {until}"),
            (None, None) => base,
        }
    }
}

/// "Once on 2026-11-13 at 21:14 (Europe/Helsinki)": a one-shot instant shown
/// in the daemon's zone `tz` rather than the offset it was submitted with.
pub(crate) fn describe_once(at: &DateTime<FixedOffset>, tz: Tz) -> String {
    let local = at.with_timezone(&tz);
    format!("Once on {} ({})", local.format("%Y-%m-%d at %H:%M"), tz.name())
}

/// "30 minutes", "hour", "2 hours 30 minutes", "day".
pub(crate) fn duration_phrase(seconds: i64) -> String {
    let units = [(86_400, "day"), (3_600, "hour"), (60, "minute"), (1, "second")];
    let mut rest = seconds;
    let mut parts = Vec::new();
    for (size, name) in units {
        let count = rest / size;
        rest %= size;
        if count > 0 {
            parts.push((count, name));
        }
    }
    match parts.as_slice() {
        [] => "0 seconds".into(),
        [(1, name)] => (*name).to_string(),
        _ => parts
            .iter()
            .map(|(count, name)| format!("{count} {name}{}", if *count == 1 { "" } else { "s" }))
            .collect::<Vec<_>>()
            .join(" "),
    }
}

#[derive(Debug, PartialEq)]
enum Field {
    All,
    Step(u32),
    Range(u32, u32),
    List(Vec<u32>),
}

fn field(raw: &str, max: u32) -> Option<Field> {
    if raw == "*" {
        return Some(Field::All);
    }
    if let Some(step) = raw.strip_prefix("*/") {
        return step.parse().ok().filter(|n| *n > 0).map(Field::Step);
    }
    if let Some((a, b)) = raw.split_once('-') {
        let (a, b) = (a.parse().ok()?, b.parse().ok()?);
        return (a <= b && b <= max).then_some(Field::Range(a, b));
    }
    let values = raw.split(',').map(|v| v.parse().ok().filter(|n| *n <= max)).collect::<Option<Vec<u32>>>()?;
    Some(Field::List(values))
}

fn hm(hour: u32, minute: u32) -> String {
    format!("{hour:02}:{minute:02}")
}

fn join_and(items: &[String]) -> String {
    match items {
        [] => String::new(),
        [one] => one.clone(),
        [init @ .., last] => format!("{} and {last}", init.join(", ")),
    }
}

/// Describe a 5-field (or macro) cron expression; `None` for unusual shapes.
fn describe_cron(expr: &str) -> Option<String> {
    let expanded = match expr.to_ascii_lowercase().as_str() {
        "@yearly" | "@annually" => "0 0 1 1 *".to_string(),
        "@monthly" => "0 0 1 * *".to_string(),
        "@weekly" => "0 0 * * 0".to_string(),
        "@daily" | "@midnight" => "0 0 * * *".to_string(),
        "@hourly" => "0 * * * *".to_string(),
        _ => expr.to_string(),
    };
    let parts = expanded.split_whitespace().collect::<Vec<_>>();
    let [minute, hour, dom, month, dow] = parts.as_slice() else { return None };
    let time = describe_time(field(minute, 59)?, field(hour, 23)?)?;
    let days = describe_days(dom, month, dow)?;
    if days == "every day" && time.starts_with("Every") {
        Some(time)
    } else {
        Some(format!("{time}, {days}"))
    }
}

fn describe_time(minute: Field, hour: Field) -> Option<String> {
    let every_minutes = |step: u32| if step == 1 { "Every minute".to_string() } else { format!("Every {step} minutes") };
    let last_minute = |step: u32| (59 / step) * step;
    Some(match (minute, hour) {
        (Field::All, Field::All) => "Every minute".into(),
        (Field::Step(n), Field::All) => every_minutes(n),
        (Field::List(m), Field::All) if m.len() == 1 => {
            if m[0] == 0 { "Every hour".into() } else { format!("Every hour at :{:02}", m[0]) }
        }
        (Field::List(m), Field::Step(n)) if m.len() == 1 => {
            let every = if n == 1 { "Every hour".to_string() } else { format!("Every {n} hours") };
            if m[0] == 0 { every } else { format!("{every} at :{:02}", m[0]) }
        }
        (Field::List(m), Field::List(h)) if m.len() * h.len() <= 6 => {
            let mut times = h.iter().flat_map(|hh| m.iter().map(move |mm| (*hh, *mm))).collect::<Vec<_>>();
            times.sort_unstable();
            format!("At {}", join_and(&times.iter().map(|(hh, mm)| hm(*hh, *mm)).collect::<Vec<_>>()))
        }
        (Field::All, Field::Range(a, b)) => format!("Every minute, {}–{}", hm(a, 0), hm(b, 59)),
        (Field::Step(n), Field::Range(a, b)) => format!("{}, {}–{}", every_minutes(n), hm(a, 0), hm(b, last_minute(n))),
        (Field::Step(n), Field::List(h)) if h.len() == 1 => {
            format!("{}, {}–{}", every_minutes(n), hm(h[0], 0), hm(h[0], last_minute(n)))
        }
        (Field::List(m), Field::Range(a, b)) if m.len() == 1 => {
            let lead = if m[0] == 0 { "Every hour".to_string() } else { format!("Every hour at :{:02}", m[0]) };
            format!("{lead}, {}–{}", hm(a, m[0]), hm(b, m[0]))
        }
        _ => return None,
    })
}

fn weekday(raw: &str) -> Option<usize> {
    let names = ["SUN", "MON", "TUE", "WED", "THU", "FRI", "SAT"];
    if let Some(index) = names.iter().position(|name| raw.eq_ignore_ascii_case(name)) {
        return Some(index);
    }
    raw.parse::<usize>().ok().filter(|n| *n <= 7).map(|n| n % 7)
}

fn month_index(raw: &str) -> Option<usize> {
    if let Some(index) = MONTHS.iter().position(|name| raw.eq_ignore_ascii_case(&name[..3])) {
        return Some(index);
    }
    raw.parse::<usize>().ok().filter(|n| (1..=12).contains(n)).map(|n| n - 1)
}

fn describe_days(dom: &str, month: &str, dow: &str) -> Option<String> {
    let months = if month == "*" {
        None
    } else {
        let names = month.split(',').map(|m| month_index(m).map(|i| MONTHS[i].to_string())).collect::<Option<Vec<_>>>()?;
        Some(join_and(&names))
    };
    let days = match (dom, dow) {
        ("*", "*") => match &months {
            None => "every day".to_string(),
            Some(m) => format!("every day in {m}"),
        },
        ("*", dow) => {
            let text = if let Some((a, b)) = dow.split_once('-') {
                format!("{} to {}", DAYS[weekday(a)?], DAYS[weekday(b)?])
            } else {
                let names = dow.split(',').map(|d| weekday(d).map(|i| DAYS[i].to_string())).collect::<Option<Vec<_>>>()?;
                if names.len() == 1 { format!("every {}", names[0]) } else { format!("on {}", join_and(&names)) }
            };
            match &months {
                None => text,
                Some(m) => format!("{text} in {m}"),
            }
        }
        (dom, "*") => {
            let Field::List(values) = field(dom, 31)? else { return None };
            if values.contains(&0) {
                return None;
            }
            let label = if values.len() == 1 { "day" } else { "days" };
            let list = join_and(&values.iter().map(ToString::to_string).collect::<Vec<_>>());
            match &months {
                None => format!("on {label} {list} of every month"),
                Some(m) => format!("on {label} {list} of {m}"),
            }
        }
        _ => return None,
    };
    Some(days)
}
