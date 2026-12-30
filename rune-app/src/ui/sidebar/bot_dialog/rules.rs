//! Small rules of the dialog's fields, as the web app has them.

use rune::TextEdit;

use super::{
    AUTO_COMPACT_MAX, AUTO_COMPACT_MIN, AUTO_COMPACT_STEP, DEFAULT_AUTO_COMPACT_TOKENS,
    FORK_SUFFIX, MAX_BOT_NAME_CHARS,
};

/// Builds `<name> (fork)` clamped to [`MAX_BOT_NAME_CHARS`] while preserving ` (fork)`.
pub fn format_fork_bot_name(source_name: &str) -> String {
    let trimmed = source_name.trim();
    let max_base = MAX_BOT_NAME_CHARS - FORK_SUFFIX.len();
    let base: String = trimmed.chars().take(max_base).collect();
    format!("{}{FORK_SUFFIX}", base.trim_end())
}

/// The nearest point of the slider's 100k–900k grid (`snapAutoCompactTokens`).
pub fn snap_tokens(tokens: u64) -> u64 {
    if tokens == 0 {
        return DEFAULT_AUTO_COMPACT_TOKENS;
    }
    let clamped = tokens.clamp(AUTO_COMPACT_MIN, AUTO_COMPACT_MAX);
    (clamped + AUTO_COMPACT_STEP / 2) / AUTO_COMPACT_STEP * AUTO_COMPACT_STEP
}

/// `250k`, `1.5M` (`formatTokenCount`).
pub fn format_tokens(tokens: u64) -> String {
    if tokens >= 1_000_000 {
        format!("{:.1}M", tokens as f64 / 1_000_000.0)
    } else if tokens >= 1_000 {
        format!("{}k", (tokens + 500) / 1_000)
    } else {
        tokens.to_string()
    }
}

/// Free tiers known to record text (`utilityNotes.recordsText`).
pub fn records_text(model: &str) -> bool {
    let slug = model.split_once('#').map_or(
        model,
        |(slug, effort)| {
            if effort.contains('/') { model } else { slug }
        },
    );
    (model.starts_with("kilo/")
        && [":free", "/free", "-free", "-contributor"]
            .iter()
            .any(|end| slug.ends_with(end)))
        || model.starts_with("opencode-free/")
        || (model.starts_with("opencode/") && model.ends_with("-free"))
}

/// A free model by its id, whatever it comes through (`utilityNotes.isFreeModel`).
pub fn is_free_model(model: &str) -> bool {
    let model = model.to_ascii_lowercase();
    model.contains("big-pickle")
        || [":free", "/free", "-free"].iter().any(|mark| {
            model.match_indices(mark).any(|(at, _)| {
                !model[at + mark.len()..].starts_with(|c: char| c.is_ascii_alphanumeric())
            })
        })
}

/// A model of the daemon's own providers, not of another agent tool (`isNativeModel`).
pub(super) fn is_native(model: &str) -> bool {
    let provider = model.split_once('/').map_or("", |(head, _)| head);
    ![
        "antigravity",
        "agy",
        "claude-code",
        "claude-cli",
        "codex",
        "codex-cli",
    ]
    .iter()
    .any(|engine| provider.eq_ignore_ascii_case(engine))
}

pub(super) fn clamp_chars(edit: &mut TextEdit, max: usize) {
    if edit.text.chars().count() > max {
        let clamped: String = edit.text.chars().take(max).collect();
        *edit = TextEdit::new(clamped);
    }
}
