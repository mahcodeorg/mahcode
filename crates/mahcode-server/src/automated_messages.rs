//! Openings of the user-role messages that mahcode writes itself. The producers
//! build their text from these, so what reads them as "not typed by a person"
//! cannot drift from what they send.

use mahcode_agent::runner::EPHEMERAL_CONTINUATION;
use mahcode_agent::summary_guard::{COMBINE_SEED_PREFIX, HANDOFF_SEED_PREFIX};
use mahcode_core::SessionId;

/// Worker finished or needs input (`session_wake`).
pub(crate) const WORKER_WAKE_PREFIX: &str = "[worker \"";
/// A background process finished (`process_wake`).
pub(crate) const PROCESS_WAKE_PREFIX: &str = "[background process ";
/// An automation or bot schedule fired (`automation_runner`).
pub(crate) const SCHEDULED_PING_PREFIX: &str = "[Scheduled ping — \"";
/// Markers and notes mahcode puts in a transcript.
const NOTE_PREFIX: &str = "[mahcode";

pub(crate) fn scheduled_ping(name: &str, prompt: &str) -> String {
    format!("{SCHEDULED_PING_PREFIX}{name}\"]\n{prompt}")
}

pub(crate) fn handoff_seed(source: SessionId) -> String {
    format!("{HANDOFF_SEED_PREFIX}{source}`:")
}

pub(crate) fn combine_seed(total: usize, warning: Option<&str>) -> String {
    let mut seed = format!("{COMBINE_SEED_PREFIX}{total} sessions:");
    if let Some(warning) = warning {
        seed.push_str(&format!("\n\n{NOTE_PREFIX}: {warning}]"));
    }
    seed
}

/// Whether a user-role message was produced by mahcode rather than typed.
pub(crate) fn is_automated(content: &str) -> bool {
    let content = content.trim_start();
    [
        WORKER_WAKE_PREFIX,
        PROCESS_WAKE_PREFIX,
        SCHEDULED_PING_PREFIX,
        NOTE_PREFIX,
        HANDOFF_SEED_PREFIX,
        COMBINE_SEED_PREFIX,
        EPHEMERAL_CONTINUATION,
    ]
    .iter()
    .any(|prefix| content.starts_with(prefix))
}

#[cfg(test)]
#[path = "automated_messages_tests.rs"]
mod tests;
