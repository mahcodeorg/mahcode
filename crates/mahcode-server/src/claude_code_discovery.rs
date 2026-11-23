//! Model catalog entries for the local Claude Code CLI (`claude`).
//!
//! The CLI resolves its own model aliases, so the catalog lists the stable
//! aliases rather than dated model ids. Reasoning effort is passed through
//! `--effort` (see [`crate::external_turn::engine_model_args`]).

use std::collections::BTreeMap;

use mahcode_provider::DiscoveredModel;

/// Effort levels accepted by `claude --effort`.
pub const CLAUDE_EFFORTS: [&str; 5] = ["low", "medium", "high", "xhigh", "max"];

/// Returns true if the `claude` CLI is installed.
pub fn is_claude_code_installed() -> bool {
    crate::dispatch_external::find_claude_binary().is_some()
}

/// Rolling aliases resolved by the CLI to the latest model of each family.
const CLAUDE_ALIASES: [(&str, &str, bool); 5] = [
    ("default", "Claude Code (Default)", false),
    ("opus", "Claude Code · Opus", true),
    ("sonnet", "Claude Code · Sonnet", true),
    ("fable", "Claude Code · Fable", true),
    ("haiku", "Claude Code · Haiku", true),
];

/// True when `name` is one of Claude Code's rolling model aliases.
pub fn is_claude_alias(name: &str) -> bool {
    CLAUDE_ALIASES.iter().any(|(alias, _, _)| *alias == name)
}

/// Pinned model versions the CLI accepts via `--model <full name>`, matching
/// the Claude app's "More models" picker. The CLI has no list command, so
/// this mirrors the ids shipped in the installed `claude` build.
const CLAUDE_PINNED: [(&str, &str); 13] = [
    ("claude-opus-5-5", "Claude Code · Opus 5.5"),
    ("claude-sonnet-5-5", "Claude Code · Sonnet 5.5"),
    ("claude-fable-5-2", "Claude Code · Fable 5.2"),
    ("claude-haiku-5-5", "Claude Code · Haiku 5.5"),
    ("claude-fable-5-1", "Claude Code · Fable 5.1"),
    ("claude-fable-5", "Claude Code · Fable 5"),
    ("claude-opus-5", "Claude Code · Opus 5"),
    ("claude-sonnet-5", "Claude Code · Sonnet 5"),
    ("claude-opus-4-8", "Claude Code · Opus 4.8"),
    ("claude-opus-4-7", "Claude Code · Opus 4.7"),
    ("claude-opus-4-6", "Claude Code · Opus 4.6"),
    ("claude-sonnet-4-6", "Claude Code · Sonnet 4.6"),
    ("claude-haiku-4-5", "Claude Code · Haiku 4.5"),
];

/// Catalog entries routed to the Claude Code engine (`claude-code/<alias>`
/// for rolling aliases, `claude-code/<full id>` for pinned versions).
pub fn claude_code_models() -> Vec<DiscoveredModel> {
    CLAUDE_ALIASES
        .into_iter()
        .chain(CLAUDE_PINNED.into_iter().map(|(id, name)| (id, name, true)))
        .map(|(alias, name, reasoning)| DiscoveredModel {
            id: format!("claude-code/{alias}"),
            name: name.to_string(),
            base_url: "cli://claude".to_string(),
            api_key: None,
            headers: BTreeMap::new(),
            context_window_tokens: Some(200_000),
            reasoning,
            reasoning_efforts: if reasoning { CLAUDE_EFFORTS.iter().map(|e| e.to_string()).collect() } else { Vec::new() },
            vision: Some(true),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_lists_aliases_with_efforts() {
        let models = claude_code_models();
        let ids: Vec<&str> = models.iter().map(|m| m.id.as_str()).collect();
        assert_eq!(
            &ids[..5],
            ["claude-code/default", "claude-code/opus", "claude-code/sonnet", "claude-code/fable", "claude-code/haiku"]
        );
        for pinned in ["claude-code/claude-fable-5-1", "claude-code/claude-opus-4-8", "claude-code/claude-haiku-4-5"] {
            assert!(ids.contains(&pinned), "missing {pinned}");
        }
        let unique: std::collections::BTreeSet<_> = ids.iter().collect();
        assert_eq!(unique.len(), ids.len(), "duplicate catalog ids");
        assert!(models.iter().all(|m| m.base_url == "cli://claude"));
        assert!(models.iter().skip(1).all(|m| m.reasoning_efforts.len() == 5));
        assert!(models[0].reasoning_efforts.is_empty());
    }
}
