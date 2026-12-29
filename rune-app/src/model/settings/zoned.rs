//! Wall-clock and instant conversion in an IANA time zone, ported from `zonedTime.ts`.

use chrono::{DateTime, NaiveDate, NaiveDateTime, Offset, SecondsFormat, TimeZone, Utc};
use chrono_tz::Tz;

/// The computer's own zone, `UTC` when it cannot be told.
pub fn local_zone() -> String {
    iana_time_zone::get_timezone()
        .ok()
        .filter(|zone| is_valid(zone))
        .unwrap_or_else(|| "UTC".to_owned())
}

pub fn is_valid(zone: &str) -> bool {
    zone.parse::<Tz>().is_ok()
}

/// Every zone, `UTC` first, that matches what was typed.
pub fn search(query: &str) -> Vec<&'static str> {
    let query = query.trim().to_lowercase().replace(' ', "_");
    std::iter::once("UTC")
        .chain(
            chrono_tz::TZ_VARIANTS
                .iter()
                .map(|zone| zone.name())
                .filter(|name| *name != "UTC"),
        )
        .filter(|name| name.to_lowercase().contains(&query))
        .collect()
}

fn zone(name: &str) -> Option<Tz> {
    name.parse().ok()
}

fn offset_ms(instant_ms: i64, zone: Tz) -> Option<i64> {
    let instant = DateTime::from_timestamp_millis(instant_ms)?;
    let offset = zone.offset_from_utc_datetime(&instant.naive_utc());
    Some(i64::from(offset.fix().local_minus_utc()) * 1000)
}

/// `YYYY-MM-DD[THH:MM]` as the clock shows it in `zone`, to the instant.
pub fn wall_to_utc(wall: &str, name: &str) -> Option<DateTime<Utc>> {
    let zone = zone(name)?;
    let wall = wall.trim();
    let naive = NaiveDateTime::parse_from_str(wall, "%Y-%m-%dT%H:%M")
        .ok()
        .or_else(|| {
            NaiveDate::parse_from_str(wall, "%Y-%m-%d")
                .ok()?
                .and_hms_opt(0, 0, 0)
        })?;
    let guess = naive.and_utc().timestamp_millis();
    let first = guess - offset_ms(guess, zone)?;
    // A second pass settles the offset when the guess straddled a summer-time change.
    let result = guess - offset_ms(first, zone)?;
    DateTime::from_timestamp_millis(result)
}

/// The instant as `YYYY-MM-DDTHH:MM` on the clock in `zone`; empty when either is unknown.
pub fn utc_to_wall(stamp: &str, name: &str) -> String {
    match (DateTime::parse_from_rfc3339(stamp), zone(name)) {
        (Ok(instant), Some(zone)) => instant
            .with_timezone(&zone)
            .format("%Y-%m-%dT%H:%M")
            .to_string(),
        _ => String::new(),
    }
}

/// An instant as `Date.toISOString` writes it.
pub fn iso(instant: DateTime<Utc>) -> String {
    instant.to_rfc3339_opts(SecondsFormat::Millis, true)
}

/// "Tue, 30 Dec, 09:00" on the clock in `zone`; the text as it is when it cannot be read.
pub fn run_time(stamp: &str, name: &str) -> String {
    match (DateTime::parse_from_rfc3339(stamp), zone(name)) {
        (Ok(instant), Some(zone)) => instant
            .with_timezone(&zone)
            .format("%a, %-d %b, %H:%M")
            .to_string(),
        _ => stamp.to_owned(),
    }
}
