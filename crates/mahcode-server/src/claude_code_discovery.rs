//! Model catalog entries for the local Claude Code CLI (`claude`).
//!
//! The catalog is discovered live from the CLI (see
//! [`crate::claude_code_models_probe`]); a hardcoded list is the fallback. Reasoning effort is passed through
//! `--effort` (see [`crate::external_turn::engine_model_args`]).

use std::collections::BTreeMap;

use mahcode_provider::DiscoveredModel;

use crate::claude_code_models_probe::ClaudeModelEntry;

/// Effort levels accepted by `claude --effort`.
pub const CLAUDE_EFFORTS: [&str; 5] = ["low", "medium", "high", "xhigh", "max"];

/// Returns true if the `claude` CLI is installed.
pub fn is_claude_code_installed() -> bool {
    crate::dispatch_external::find_claude_binary().is_some()
}

/// Rolling aliases resolved by the CLI to the latest model of each family
/// (fallback when the live probe fails).
const CLAUDE_ALIASES: [(&str, &str, bool); 5] = [
    ("default", "Claude Code (Default)", false),
    ("opus", "Claude Code · Opus", true),
    ("sonnet", "Claude Code · Sonnet", true),
    ("fable", "Claude Code · Fable", true),
    ("haiku", "Claude Code · Haiku", true),
];

/// Older pinned model versions (fallback when the live probe fails). The
/// latest version of each family is covered by the aliases above.
const CLAUDE_PINNED: [(&str, &str); 9] = [
    ("claude-fable-5-1", "Claude Code · Fable 5.1"),
    ("claude-fable-5", "Claude Code · Fable 5"),
    ("claude-opus-5", "Claude Code · Opus 5"),
    ("claude-sonnet-5", "Claude Code · Sonnet 5"),
    ("claude-opus-4-8", "Claude Code · Opus 4.8"),
    ("claude-opus-4-7", "Claude Code · Opus 4.7"),
    ("claude-opus-4-6", "Claude Code · Opus 4.6"),
    ("claude-sonnet-4-6", "Claude Code · Sonnet 4.6"),
    ("claude-haiku-4-5-20251001", "Claude Code · Haiku 4.5"),
];

fn cli_model(value: &str, name: String, reasoning_efforts: Vec<String>) -> DiscoveredModel {
    DiscoveredModel {
        id: format!("claude-code/{value}"),
        name,
        base_url: "cli://claude".to_string(),
        api_key: None,
        headers: BTreeMap::new(),
        context_window_tokens: Some(200_000),
        reasoning: !reasoning_efforts.is_empty(),
        reasoning_efforts,
        vision: Some(true),
    }
}

fn all_efforts() -> Vec<String> {
    CLAUDE_EFFORTS.iter().map(|e| e.to_string()).collect()
}

fn pinned_models() -> impl Iterator<Item = DiscoveredModel> {
    CLAUDE_PINNED.into_iter().map(|(id, name)| cli_model(id, name.to_string(), all_efforts()))
}

/// Hardcoded fallback catalog (`claude-code/<alias>` for rolling aliases,
/// `claude-code/<full id>` for pinned versions).
pub fn claude_code_models() -> Vec<DiscoveredModel> {
    CLAUDE_ALIASES
        .into_iter()
        .map(|(value, name, reasoning)| {
            cli_model(value, name.to_string(), if reasoning { all_efforts() } else { Vec::new() })
        })
        .chain(pinned_models())
        .collect()
}

/// Builds catalog entries from the CLI's live model list, followed by the
/// older pinned versions the CLI does not list itself (it only reports the
/// rolling aliases). Pinned versions the CLI already reports, by value or by
/// resolved model, are skipped.
pub fn claude_code_models_from(entries: &[ClaudeModelEntry]) -> Vec<DiscoveredModel> {
    let known = |id: &str| {
        entries.iter().any(|e| {
            e.value == id || e.resolved_model.as_deref().is_some_and(|r| r == id || r.starts_with(&format!("{id}[")))
        })
    };
    let pinned: Vec<DiscoveredModel> =
        pinned_models().filter(|m| !known(m.id.trim_start_matches("claude-code/"))).collect();
    entries
        .iter()
        .map(|entry| {
            let name = if entry.value == "default" {
                default_name(entry, entries)
            } else {
                format!("Claude Code · {}", entry_label(entry))
            };
            let efforts = if entry.supports_effort { entry.supported_effort_levels.clone() } else { Vec::new() };
            let mut model = cli_model(&entry.value, name, efforts);
            model.reasoning = entry.supports_effort;
            model
        })
        .chain(pinned)
        .collect()
}

/// Returns a versioned label like `"Opus 5.6"` when `display_name` omits the
/// version (e.g. `"Opus"`) and `description` starts with `"Opus 5.6 · …"`.
fn entry_label(entry: &ClaudeModelEntry) -> &str {
    let display = entry.display_name.trim();
    if display.chars().any(|c| c.is_ascii_digit()) {
        return display;
    }
    if let Some(desc) = entry.description.as_deref() {
        let head = desc.split('·').next().unwrap_or(desc).trim();
        if !head.is_empty()
            && head.len() > display.len()
            && head.starts_with(display)
            && head[display.len()..].starts_with(' ')
            && head.chars().any(|c| c.is_ascii_digit())
        {
            return head;
        }
    }
    display
}

/// `Claude Code · Default (Opus 5.5)` using the display name of another entry
/// resolving to the same model, else `Claude Code (Default)`.
fn default_name(default: &ClaudeModelEntry, entries: &[ClaudeModelEntry]) -> String {
    default
        .resolved_model
        .as_deref()
        .and_then(|resolved| {
            entries
                .iter()
                .find(|e| e.value != "default" && e.resolved_model.as_deref() == Some(resolved))
        })
        .map(|e| format!("Claude Code · Default ({})", entry_label(e)))
        .unwrap_or_else(|| "Claude Code (Default)".to_string())
}

#[cfg(test)]
#[path = "claude_code_discovery_tests.rs"]
mod tests;
