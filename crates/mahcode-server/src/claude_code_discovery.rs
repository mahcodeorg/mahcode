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

/// Catalog entries routed to the Claude Code engine (`claude-code/<alias>`).
pub fn claude_code_models() -> Vec<DiscoveredModel> {
    [
        ("default", "Claude Code (Default)", false),
        ("opus", "Claude Code · Opus", true),
        ("sonnet", "Claude Code · Sonnet", true),
        ("haiku", "Claude Code · Haiku", true),
    ]
    .into_iter()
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
        assert_eq!(ids, ["claude-code/default", "claude-code/opus", "claude-code/sonnet", "claude-code/haiku"]);
        assert!(models.iter().all(|m| m.base_url == "cli://claude"));
        assert_eq!(models[1].reasoning_efforts.len(), 5);
        assert!(models[0].reasoning_efforts.is_empty());
    }
}
