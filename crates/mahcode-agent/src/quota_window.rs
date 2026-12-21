//! Recognition of long quota / usage-window exhaustion in provider errors.
//!
//! A 429 caused by a multi-hour usage window (for example "5-hour limit,
//! resets in 1h 14m") cannot be fixed by the runner's short backoff retries,
//! so the runner fails fast and tells the user how to resume instead.

use std::time::Duration;

/// Resets further away than this are not worth retrying inside a turn.
pub const MAX_RETRYABLE_RESET: Duration = Duration::from_secs(120);

const MARKERS: [&str; 5] = [
    "usage limit",
    "quota",
    "resets in",
    "try again in",
    "retry after",
];

/// Markers that mean a quota window even when no reset time is stated.
const STRONG_MARKERS: [&str; 2] = ["usage limit", "quota"];

const RESET_PHRASES: [&str; 3] = ["resets in", "try again in", "retry after"];

/// Classification of a quota-window error message.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct QuotaWindow {
    /// Time until the window resets, when the message states one.
    pub reset_in: Option<Duration>,
    /// The message names a usage limit or quota (not just a retry hint).
    pub strong: bool,
}

impl QuotaWindow {
    /// True when retrying within the turn is pointless: the reset is longer
    /// than [`MAX_RETRYABLE_RESET`], or unknown on a strong quota message.
    pub fn is_long(&self) -> bool {
        match self.reset_in {
            Some(reset) => reset > MAX_RETRYABLE_RESET,
            None => self.strong,
        }
    }
}

/// Detect quota-window exhaustion in `message` (case-insensitive).
pub fn detect(message: &str) -> Option<QuotaWindow> {
    let lower = message.to_lowercase();
    if !MARKERS.iter().any(|marker| lower.contains(marker)) {
        return None;
    }
    Some(QuotaWindow {
        reset_in: parse_reset_duration(&lower),
        strong: STRONG_MARKERS.iter().any(|marker| lower.contains(marker)),
    })
}

/// Parse durations such as `resets in 1h 14m`, `try again in 2 hours`,
/// `retry after 45s`. Returns `None` when no phrase or unit is understood.
pub fn parse_reset_duration(message: &str) -> Option<Duration> {
    let lower = message.to_lowercase();
    for phrase in RESET_PHRASES {
        let Some(start) = lower.find(phrase) else {
            continue;
        };
        if let Some(duration) = parse_units(&lower[start + phrase.len()..]) {
            return Some(duration);
        }
    }
    None
}

fn parse_units(text: &str) -> Option<Duration> {
    let mut total_ms = 0.0f64;
    let mut found = false;
    let mut chars = text.trim_start().chars().peekable();
    loop {
        while chars.next_if(|c| c.is_whitespace() || *c == ',').is_some() {}
        let mut number = String::new();
        while let Some(c) = chars.next_if(|c| c.is_ascii_digit() || *c == '.') {
            number.push(c);
        }
        let Ok(value) = number.parse::<f64>() else {
            break;
        };
        while chars.next_if(|c| c.is_whitespace()).is_some() {}
        let mut unit = String::new();
        while let Some(c) = chars.next_if(char::is_ascii_alphabetic) {
            unit.push(c);
        }
        let factor_ms = match unit.as_str() {
            "ms" | "msec" | "millisecond" | "milliseconds" => 1.0,
            "s" | "sec" | "secs" | "second" | "seconds" => 1000.0,
            "m" | "min" | "mins" | "minute" | "minutes" => 60_000.0,
            "h" | "hr" | "hrs" | "hour" | "hours" => 3_600_000.0,
            "d" | "day" | "days" => 86_400_000.0,
            _ => break,
        };
        total_ms += value * factor_ms;
        found = true;
    }
    (found && total_ms.is_finite()).then(|| Duration::from_millis(total_ms as u64))
}

/// Render a duration like `1h 14m`, `14m`, or `45s`.
pub fn format_duration(duration: Duration) -> String {
    let secs = duration.as_secs();
    let (h, m, s) = (secs / 3600, (secs % 3600) / 60, secs % 60);
    match (h, m) {
        (0, 0) => format!("{s}s"),
        (0, _) => format!("{m}m"),
        (_, 0) => format!("{h}h"),
        _ => format!("{h}h {m}m"),
    }
}

/// Append resume guidance to the provider's own message.
pub fn actionable_message(provider_message: &str, window: &QuotaWindow) -> String {
    let reset = window
        .reset_in
        .map(|reset| format!("; resets in {}", format_duration(reset)))
        .unwrap_or_default();
    let provider_message = provider_message.trim_end().trim_end_matches('.');
    format!(
        "{provider_message}. Usage limit reached{reset}. The conversation is saved \
         — send a message (e.g. \"continue\") to resume after the reset, or switch model."
    )
}

/// For a 429 that exhausted a long quota window, build the non-retryable
/// error carrying resume guidance. Short or generic 429s return `None`.
pub fn long_window_error(
    error: &mahcode_provider::ProviderError,
) -> Option<mahcode_provider::ProviderError> {
    let message = match error {
        mahcode_provider::ProviderError::RateLimit(message) => message,
        mahcode_provider::ProviderError::ApiError {
            status: 429,
            message,
        } => message,
        _ => return None,
    };
    let window = detect(message)?;
    window
        .is_long()
        .then(|| mahcode_provider::ProviderError::RateLimit(actionable_message(message, &window)))
}

#[cfg(test)]
#[path = "quota_window_tests.rs"]
mod tests;
