//! How old a fact on the page is, measured from when it was said, and when age
//! alone may take it off.

use std::collections::HashMap;

use mahcode_core::Message;

use crate::bot_context::ContextItem;

/// Age alone never retires an item stated more recently than this: long enough
/// that a break of a day or a weekend's end does not make running work stale.
pub(crate) const STALE_MIN_AGE_MS: i64 = 48 * HOUR_MS;
const HOUR_MS: i64 = 3_600_000;

/// When each message was written (ms), by message id.
pub(crate) type SaidTimes = HashMap<String, i64>;

pub(crate) fn said_times(history: &[Message]) -> SaidTimes {
    history
        .iter()
        .map(|m| (m.id.to_string(), m.created_at.timestamp_millis()))
        .collect()
}

fn source_time(item: &ContextItem, said: &SaidTimes) -> Option<i64> {
    said.get(item.source_message_id.as_deref()?).copied()
}

/// When the fact was first on record. An item read from an old history was said
/// long before it was stored.
pub(crate) fn added_at(item: &ContextItem, said: &SaidTimes) -> i64 {
    source_time(item, said).map_or(item.created_at, |at| at.min(item.created_at))
}

/// When the fact was last stated or confirmed. A rewrite by the clean-up does
/// not count as stating it again.
pub(crate) fn stated_at(item: &ContextItem, said: &SaidTimes) -> i64 {
    let Some(source) = source_time(item, said) else {
        return item.confirmed_at.unwrap_or(item.created_at);
    };
    // A confirmation on its own leaves the source message as it was.
    let confirmed = item
        .confirmed_at
        .filter(|at| *at != item.created_at && *at != item.updated_at);
    confirmed.map_or(source, |at| at.max(source))
}

/// A span in the words the history shows.
pub(crate) fn span_words(ms: i64) -> String {
    let hours = ms.max(0) / HOUR_MS;
    let (count, unit) = if hours < 48 {
        (hours, "hour")
    } else {
        (hours / 24, "day")
    };
    let plural = if count == 1 { "" } else { "s" };
    format!("{count} {unit}{plural}")
}

#[cfg(test)]
#[path = "bot_context_age_tests.rs"]
mod bot_context_age_tests;
