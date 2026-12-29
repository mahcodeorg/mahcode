//! Small presentation formatting helpers shared across UI components.

/// Note for a utility call queued behind the daemon's parallel-call limit.
pub const WAITING_FOR_SLOT: &str = "Waiting for a free slot";

/// Format a millisecond duration (`0s`, `1m 05s`, `1h 02m`).
pub fn format_duration(ms: i64) -> String {
    let total = ms.max(0) / 1000;
    if total < 60 {
        return format!("{total}s");
    }
    let m = total / 60;
    let s = total % 60;
    if m < 60 {
        return format!("{m}m {s:02}s");
    }
    let h = m / 60;
    format!("{h}h {:02}m", m % 60)
}

/// Format a retry countdown note.
pub fn retry_text(attempt: u32, max_retries: u32, retry_in_seconds: u64) -> String {
    format!("Retrying {attempt} of {max_retries} in {retry_in_seconds}s")
}
