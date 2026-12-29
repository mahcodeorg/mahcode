//! Local-time labels for message stamps.

use chrono::{DateTime, Datelike, Local, NaiveDate};

fn local(stamp: &str) -> Option<DateTime<Local>> {
    DateTime::parse_from_rfc3339(stamp)
        .ok()
        .map(|t| t.with_timezone(&Local))
}

/// The calendar day of a stamp, empty when it does not parse.
pub fn day_key(stamp: &str) -> String {
    local(stamp).map_or_else(String::new, |t| t.date_naive().to_string())
}

pub fn clock(stamp: &str) -> String {
    local(stamp).map_or_else(String::new, |t| t.format("%H:%M").to_string())
}

/// "Today", "Yesterday", "Mon, 3 March", with the year once it differs.
pub fn day_label(stamp: &str, today: NaiveDate) -> String {
    let Some(t) = local(stamp) else {
        return String::new();
    };
    let date = t.date_naive();
    if date == today {
        "Today".into()
    } else if today.pred_opt() == Some(date) {
        "Yesterday".into()
    } else if date.year() == today.year() {
        date.format("%a, %-d %B").to_string()
    } else {
        date.format("%-d %B %Y").to_string()
    }
}

/// "Today", "Yesterday", "27 Dec", with the year once it differs.
pub fn day_short(stamp: &str, today: NaiveDate) -> String {
    let Some(t) = local(stamp) else {
        return String::new();
    };
    let date = t.date_naive();
    if date == today {
        "Today".into()
    } else if today.pred_opt() == Some(date) {
        "Yesterday".into()
    } else if date.year() == today.year() {
        date.format("%-d %b").to_string()
    } else {
        date.format("%-d %b %Y").to_string()
    }
}

pub fn today() -> NaiveDate {
    Local::now().date_naive()
}

/// How long until a stamp: `in 1h 12m`, `in 45m`, or `now`.
pub fn countdown(stamp: &str) -> String {
    let Some(target) = local(stamp) else {
        return String::new();
    };
    let left = target.signed_duration_since(Local::now());
    let minutes = left.num_minutes();
    match (left.num_seconds(), minutes) {
        (..=0, _) => "now".into(),
        (_, 0) => "in <1m".into(),
        (_, 1..60) => format!("in {minutes}m"),
        (_, 60..1440) => format!("in {}h {}m", minutes / 60, minutes % 60),
        _ => format!("in {}d {}h", minutes / 1440, minutes % 1440 / 60),
    }
}

/// A stamp's clock time, with the day when that is not today.
pub fn moment(stamp: &str) -> String {
    match local(stamp) {
        Some(t) if t.date_naive() != today() => t.format("%-d %b, %H:%M").to_string(),
        _ => clock(stamp),
    }
}

/// "30 Dec, 07:00" in local time; the text as it is when it does not parse.
pub fn date_time(stamp: &str) -> String {
    local(stamp).map_or_else(
        || stamp.to_owned(),
        |t| t.format("%-d %b, %H:%M").to_string(),
    )
}

/// The same for milliseconds since the epoch.
pub fn date_time_ms(millis: i64) -> String {
    DateTime::from_timestamp_millis(millis).map_or_else(String::new, |t| {
        t.with_timezone(&Local).format("%-d %b, %H:%M").to_string()
    })
}

/// "30 Dec" for seconds since the epoch.
pub fn day_of_seconds(seconds: i64) -> Option<String> {
    DateTime::from_timestamp(seconds, 0)
        .map(|t| t.with_timezone(&Local).format("%-d %b").to_string())
}
