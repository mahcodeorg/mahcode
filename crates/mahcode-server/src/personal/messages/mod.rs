//! Personal bots message each other. A message travels
//! `message_bot` → `bot_messages` row ([`store`]) → [`deliver`] → a turn of its
//! own in the other bot's chat, under a header only the daemon writes, limited
//! to what the sender may do ([`super::turn_limit`]). Nothing that bot writes
//! goes back by itself: it answers with `message_bot` and reaches its person
//! with `tell_person` ([`tool`]).

pub(crate) mod deliver;
pub(crate) mod store;
pub(crate) mod tool;

use crate::db_bots::BotRecord;

/// Bot-to-bot messages in a row before a person has to write.
pub(crate) const MAX_HOPS: u32 = 6;
/// Messages between two bots, both ways, per [`PAIR_WINDOW_SECS`].
pub(crate) const PAIR_LIMIT: i64 = 10;
pub(crate) const PAIR_WINDOW_SECS: i64 = 10 * 60;
/// Longest "who it belongs to".
pub(crate) const MAX_OWNER_CHARS: usize = 40;

/// One line that cannot break out of a label.
pub(crate) fn plain(raw: &str) -> String {
    let cleaned: String = raw
        .chars()
        .map(|c| match c {
            '"' | '[' | ']' => '\'',
            c if c.is_control() || c == '\u{2028}' || c == '\u{2029}' => ' ',
            c => c,
        })
        .collect();
    cleaned.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// "Who it belongs to" as stored.
pub(crate) fn validate_owner(raw: &str) -> Result<String, String> {
    let owner = plain(raw);
    if owner.chars().count() > MAX_OWNER_CHARS {
        return Err(format!("\"Who it belongs to\" is at most {MAX_OWNER_CHARS} characters"));
    }
    Ok(owner)
}

/// What a message from `from` looks like to the bot that gets it. Every line of
/// the text is quoted, so nothing in it can pass for a label of the daemon's or
/// for the person's own words.
pub(crate) fn labelled(from: &BotRecord, owner: &str, hops: u32, body: &str) -> String {
    let whose = match owner {
        "" => String::new(),
        owner => format!(", belongs to {}", plain(owner)),
    };
    let last = if hops >= MAX_HOPS {
        " This exchange is at its limit: don't reply to that bot."
    } else {
        ""
    };
    let quoted: Vec<String> = body
        .split(['\n', '\r', '\u{85}', '\u{2028}', '\u{2029}'])
        .filter(|line| !line.trim().is_empty())
        .map(|line| format!("> {}", line.replace(char::is_control, " ")))
        .collect();
    format!(
        "{}\"{}\"{whose}. Not your person or the owner. Your answer text reaches nobody: use `message_bot` or `tell_person`.{last}]\n{}",
        mahcode_agent::attribution::BOT_MESSAGE_PREFIX,
        plain(&from.name),
        quoted.join("\n")
    )
}

#[cfg(test)]
#[path = "tests.rs"]
mod tests;
