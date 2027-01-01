//! The telemetry figures, as `frontend/src/session/telemetry.ts` derives them.

use super::types::{Message, Role, TokenUsage};

/// Used only for the percentage when the catalog omits a limit.
pub const FALLBACK_WINDOW: u64 = 1_000_000;
const BOT_CHECKPOINT: &str = "[mahcode:bot-checkpoint]";

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CompactionSettings {
    pub model: Option<String>,
    pub context_limit: Option<u64>,
    pub session_model_context_window: Option<u64>,
    pub custom_prompt: bool,
    pub settings_valid: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Watchdog {
    pub enabled: bool,
    pub available: bool,
    pub frequency_seconds: Option<u64>,
    pub running: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    Configured,
    Capped,
    Default,
    Unknown,
    Invalid,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Threshold {
    pub effective: Option<u64>,
    pub configured: Option<u64>,
    pub model_cap: Option<u64>,
    pub source: Source,
}

pub fn threshold(settings: Option<&CompactionSettings>, model_window: Option<u64>) -> Threshold {
    let cap = settings
        .map_or(model_window, |s| s.session_model_context_window)
        .filter(|v| *v > 0);
    let make = |effective, configured, model_cap, source| Threshold {
        effective,
        configured,
        model_cap,
        source,
    };
    if settings.is_some_and(|s| !s.settings_valid) {
        return make(None, None, cap, Source::Invalid);
    }
    match (settings.and_then(|s| s.context_limit), cap) {
        (Some(set), Some(cap)) => make(
            Some(set.min(cap)),
            Some(set),
            Some(cap),
            if set > cap {
                Source::Capped
            } else {
                Source::Configured
            },
        ),
        (Some(set), None) => make(Some(set), Some(set), None, Source::Configured),
        (None, Some(cap)) => make(Some(cap * 80 / 100), None, Some(cap), Source::Default),
        (None, None) => make(None, None, None, Source::Unknown),
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Level {
    #[default]
    Ok,
    Warn,
    Over,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ContextView {
    /// Latest prompt size; `None` before the first step.
    pub used: Option<u64>,
    pub window: u64,
    pub window_known: bool,
    /// Share of the window, when a sane percentage exists.
    pub ratio: f32,
    pub percent_known: bool,
    pub threshold: Threshold,
    pub threshold_ratio: Option<f32>,
    pub level: Level,
}

impl ContextView {
    /// `12.3%`, floored as the web does it.
    pub fn percent_label(&self) -> Option<String> {
        let used = self.used.filter(|_| self.percent_known)?;
        let tenths = used.saturating_mul(1000) / self.window.max(1);
        Some(format!("{}.{}%", tenths / 10, tenths % 10))
    }

    /// The whole percentage inside the phone's ring.
    pub fn percent(&self) -> Option<u32> {
        self.percent_known
            .then(|| (self.ratio * 100.0).round() as u32)
    }
}

pub fn context_view(
    last_input: Option<u64>,
    model_window: Option<u64>,
    settings: Option<&CompactionSettings>,
) -> ContextView {
    let known = model_window.filter(|w| *w > 0).or_else(|| {
        settings
            .and_then(|s| s.session_model_context_window)
            .filter(|w| *w > 0)
    });
    let window = known.unwrap_or(FALLBACK_WINDOW);
    let threshold = threshold(settings, known);
    // 0 means "not reported", never an empty context.
    let used = last_input.filter(|v| *v > 0);
    let percent_known = used.is_some_and(|u| known.is_some_and(|k| u <= k));
    let ratio = match used {
        Some(u) if percent_known => u as f32 / window as f32,
        _ => 0.0,
    };
    let threshold_ratio = threshold
        .effective
        .map(|t| (t as f32 / window as f32).min(1.0));
    let mut level = Level::Ok;
    if let (true, Some(u), Some(t)) = (percent_known, used, threshold.effective) {
        if u >= t {
            level = Level::Over;
        } else if u as f64 >= t as f64 * 0.85 {
            level = Level::Warn;
        }
    }
    if used.is_some_and(|u| known.is_some_and(|k| u > k)) {
        level = Level::Over;
    }
    ContextView {
        used,
        window,
        window_known: known.is_some(),
        ratio,
        percent_known,
        threshold,
        threshold_ratio,
        level,
    }
}

/// What the chat's messages say: cumulative tokens and the latest prompt.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Usage {
    pub total: TokenUsage,
    pub last_input: Option<u64>,
    pub last_window: Option<u64>,
}

/// The prompt size of a record: the stamped per-call size, or its input tokens.
fn context_of(usage: &TokenUsage) -> u64 {
    usage
        .context_tokens
        .filter(|v| *v > 0)
        .unwrap_or(usage.input_tokens)
}

impl Usage {
    pub fn add_step(&mut self, step: &TokenUsage) {
        self.add(step);
        self.last_input = Some(context_of(step));
        self.last_window = step.context_window.filter(|w| *w > 0);
    }

    fn add(&mut self, step: &TokenUsage) {
        let t = &mut self.total;
        t.input_tokens += step.input_tokens;
        t.output_tokens += step.output_tokens;
        t.reasoning_tokens += step.reasoning_tokens;
        t.cache_read_tokens += step.cache_read_tokens;
        t.cache_write_tokens += step.cache_write_tokens;
    }

    pub fn of(messages: &[Message]) -> Usage {
        let mut usage = Usage::default();
        for message in messages {
            // A bot's checkpoint resets the gauge without counting as a turn.
            if message.role == Role::System && message.content.starts_with(BOT_CHECKPOINT) {
                usage.last_input = Some(message.token_usage.as_ref().map_or(0, context_of));
                continue;
            }
            let Some(step) = &message.token_usage else {
                continue;
            };
            if message.role == Role::Assistant {
                usage.add_step(step);
            } else {
                usage.add(step);
            }
        }
        usage
    }
}

/// `128,000`.
pub fn group_digits(value: u64) -> String {
    let digits = value.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// `relativeTime` of the web.
pub fn relative_time(iso: &str, now_ms: i64) -> Option<String> {
    let then = chrono::DateTime::parse_from_rfc3339(iso).ok()?;
    Some(relative_time_with_date(
        then.timestamp_millis(),
        now_ms,
        || {
            then.with_timezone(&chrono::Local)
                .format("%b %-d")
                .to_string()
        },
    ))
}

pub(crate) fn relative_time_with_date(
    then_ms: i64,
    now_ms: i64,
    date: impl FnOnce() -> String,
) -> String {
    let seconds = ((now_ms - then_ms).max(0) + 500) / 1000;
    if seconds < 45 {
        return "just now".to_owned();
    }
    let minutes = (seconds + 30) / 60;
    if minutes < 60 {
        return format!("{minutes}m ago");
    }
    let hours = (minutes + 30) / 60;
    if hours < 24 {
        return format!("{hours}h ago");
    }
    let days = (hours + 12) / 24;
    if days < 7 {
        format!("{days}d ago")
    } else {
        date()
    }
}
