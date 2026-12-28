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

pub fn today() -> NaiveDate {
    Local::now().date_naive()
}
