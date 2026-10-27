# Task: Implement Unit 4.3 — Subagent Parser & Lifecycle Manager

## Objective
Implement agent profile discovery, YAML frontmatter parsing, and the `SubagentTool` in `crates/mahcode-agent/src/subagent.rs` with its sibling test file `crates/mahcode-agent/src/subagent_tests.rs`. Subagents operate hierarchically (OpenCode model) with isolated child session contexts, supporting foreground (synchronous return) and background (asynchronous green thread with event notification) modes.

## Architecture & Requirements

1. **Implementation File:** `crates/mahcode-agent/src/subagent.rs`
   - `AgentProfile`:
     - `name: String`
     - `description: String`
     - `model: Option<String>`
     - `mode: Option<String>`
     - `tools: Option<Vec<String>>`
     - `system_prompt: String`
   - YAML Frontmatter Parser:
     - `AgentProfile::parse_markdown(content: &str) -> Result<AgentProfile, AgentError>`
     - Extracts YAML between `---` fences and treats the rest of the file as `system_prompt`.
   - `AgentRegistry`:
     - `discover(workspace_root: &Path, config_dir: Option<&Path>) -> Self`
     - Scans `.mahcode/agents/*.md`, `.opencode/agent/*.md`, and `~/.config/mahcode/agents/*.md`.
     - `get(&self, name: &str) -> Option<&AgentProfile>`
     - `register(&mut self, profile: AgentProfile)`
   - `SubagentTool` (`AsyncTool` trait implementation):
     - Name: `"subagent"`
     - Parameters JSON schema:
       - `agent`: string (required) — specialized agent profile name
       - `task`: string (required) — task description/instructions
       - `mode`: string (optional, `"foreground"` or `"background"`, default `"foreground"`)
     - Constructor: receives `AgentRegistry`, `provider: Arc<dyn LlmProvider>`, `tools: ToolRegistry`, `event_bus: EventBus`, `workspace_root: PathBuf`
     - Foreground Mode:
       - Spawns child `Session` with `parent_session_id = Some(parent_id)`.
       - Creates child tool registry filtered by `profile.tools` (if specified).
       - Instantiates child `SessionRunner` and executes `run_turn(Some(task), child_cancel_token)`.
       - Returns final completion text as tool result.
     - Background Mode:
       - Spawns child runner inside `tokio::spawn`.
       - Returns immediate status JSON: `{"status": "spawned", "child_session_id": "...", "mode": "background"}`.
       - When child finishes, publishes completion notification to `EventBus`.

2. **Sibling Test File:** `crates/mahcode-agent/src/subagent_tests.rs`
   - Test YAML frontmatter parsing (header fields, system prompt body, defaults).
   - Test profile discovery across mocked workspace directories.
   - Test foreground subagent invocation with a `MockProvider`.
   - Test background subagent spawn + completion notification delivery via `EventBus`.
   - Test subagent tool filtering: child only receives allowed tools according to `profile.tools`.
   - Test cancellation: cancelling parent token cancels child execution.

3. **Crate Root Integration:** `crates/mahcode-agent/src/lib.rs`
   - `pub mod subagent;`
   - Re-exports: `AgentProfile`, `AgentRegistry`, `SubagentTool`.
   - `#[cfg(test)] mod subagent_tests;`

4. **Dependencies:**
   - Add `serde_yaml = "0.9"` or parse YAML using existing serde or yaml parser. Check `Cargo.toml` dependencies.

5. **Ground Rules:**
   - Pure Rust (2024 edition).
   - Hard cap 1,000 lines per file; target 300–500 lines.
   - Separate test file `subagent_tests.rs`.
   - All workspace gates must pass (`cargo check`, `cargo test`, `cargo clippy`).
