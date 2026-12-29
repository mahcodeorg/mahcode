//! Small presentation formatting helpers shared across UI components.

/// Note for a utility call queued behind the daemon's parallel-call limit.
pub const WAITING_FOR_SLOT: &str = "Waiting for a free slot";

pub use crate::model::processes::format_duration;

/// Format a retry countdown note.
pub fn retry_text(attempt: u32, max_retries: u32, retry_in_seconds: u64) -> String {
    format!("Retrying {attempt} of {max_retries} in {retry_in_seconds}s")
}
