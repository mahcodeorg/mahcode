//! Openings of the user-role messages that mahcode writes itself. The producers
//! build their text from these, so what reads them as "not typed by a person"
//! cannot drift from what they send.

use mahcode_agent::attribution::{NOTE_PREFIX, Senders};
pub(crate) use mahcode_agent::attribution::{
    MAILBOX_PREFIX, PROCESS_WAKE_PREFIX, SCHEDULED_PING_PREFIX, WORKER_WAKE_PREFIX, is_automated,
};
use mahcode_agent::summary_guard::{COMBINE_SEED_PREFIX, HANDOFF_SEED_PREFIX};
use mahcode_core::SessionId;

use crate::db::Database;

/// Who sent `session_id`'s messages. A failed lookup only loses the labels of
/// other sessions' messages, never a summary.
pub(crate) fn senders(db: &Database, session_id: SessionId) -> Senders {
    let origins = db
        .list_message_origins_for_session(session_id)
        .unwrap_or_else(|error| {
            tracing::warn!(%session_id, %error, "failed to load message origins");
            Default::default()
        });
    let parents = match db.get_session(&session_id) {
        Ok(Some(session)) => [session.owner_session_id, session.parent_session_id]
            .into_iter()
            .flatten()
            .collect(),
        _ => Vec::new(),
    };
    Senders::new(origins, parents)
}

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

#[cfg(test)]
#[path = "automated_messages_tests.rs"]
mod tests;
#[cfg(test)]
#[path = "summary_attribution_tests.rs"]
mod summary_attribution_tests;
