//! Argument struct for the `subagent` / `spawn_agent` tools.

use serde::Deserialize;

/// Tool invocation arguments for [`SubagentTool`] (`spawn_agent` / `subagent`).
///
/// Supports two flexible invocation patterns:
/// 1. File-based: `{ "path": ".mc/agents/coder.md", "prompt": "..." }`
/// 2. Named profile: `{ "name": "coder", "prompt": "..." }`; named ad-hoc
///    profiles require a nonempty `system_prompt`.
///    (also accepts legacy aliases `agent` for `name` and `task` for `prompt`).
#[derive(Debug, Default, Deserialize)]
pub(crate) struct SubagentArgs {
    /// Optional path to a markdown file defining the agent's prompt/settings.
    #[serde(default)]
    pub(crate) path: Option<String>,
    /// Canonical name of a discovered profile, or an explicit ad-hoc name with system_prompt.
    #[serde(default)]
    pub(crate) name: Option<String>,
    /// Alias for `name`.
    #[serde(default)]
    pub(crate) agent: Option<String>,
    /// Task-specific display label chosen by the parent, without changing the
    /// canonical profile name or the child's persona.
    #[serde(default)]
    pub(crate) display_name: Option<String>,
    /// Task instructions / prompt for the spawned agent to execute.
    #[serde(default)]
    pub(crate) prompt: Option<String>,
    /// Alias for `prompt`.
    #[serde(default)]
    pub(crate) task: Option<String>,
    /// Nonempty system prompt explicitly opts a missing named profile into ad-hoc execution.
    #[serde(default)]
    pub(crate) system_prompt: Option<String>,
    /// Optional model identifier override for the spawned agent.
    #[serde(default)]
    pub(crate) model: Option<String>,
    /// Optional list of allowed tool names for the spawned agent.
    #[serde(default)]
    pub(crate) tools: Option<Vec<String>>,
    /// Explicit execution mode override. If omitted, the profile mode is used,
    /// falling back to foreground when the profile does not specify one.
    #[serde(default)]
    pub(crate) mode: Option<String>,
    /// `current` (default), `new` or `{"id": ...}`; background children only.
    #[serde(default)]
    pub(crate) workspace: Option<serde_json::Value>,
}
