# Task: Implement Unit 4.5 — The Overseer Engine & Debuggable Run Tracing

## Objective
Implement the Overseer Engine in `crates/mahcode-agent/src/overseer.rs` with its sibling test file `crates/mahcode-agent/src/overseer_tests.rs`. The Overseer is an unopinionated, user-programmable meta-supervisor running above the Manager in ephemeral parallel background tasks. It monitors for drift (`watcher.md`), recovers from stalls/idleness and post-compaction (`onstop.md`), and invokes standard session tools (`send_message`, `compact`, `interrupt`). Every execution produces a structured, debuggable `OverseerRunRecord` and emits observability events to the `EventBus`.

## Architecture & Requirements

1. **Recipe Models & Parsing:**
   - `OverseerFrequency`:
     - `messages: Option<usize>`
     - `interval_seconds: Option<u64>`
   - `OverseerRecipe`:
     - `name: String` ("watcher", "onstop", "compact")
     - `frequency: Option<OverseerFrequency>`
     - `context_window: usize` (number of recent messages to digest, default 20)
     - `model: Option<String>`
     - `tools: Vec<String>` (allowed tools, e.g. `["send_message", "interrupt", "compact"]`)
     - `prompt: String` (Markdown body after YAML frontmatter)
     - `parse_markdown(name: &str, content: &str) -> Result<Self, AgentError>`
   - Default Recipe Scaffolding:
     - Methods returning default templates for `watcher.md`, `onstop.md`, and `compact.md`.
     - `ensure_scaffolded(workspace_root: &Path, recipe_name: &str) -> std::io::Result<PathBuf>`

2. **Run Tracing & Telemetry (`OverseerRunRecord`):**
   - Struct `OverseerRunRecord`:
     - `id: String` (UUID v4)
     - `session_id: SessionId`
     - `recipe: String`
     - `trigger: String` (e.g. `"message_count:30"`, `"onstop"`, `"post_compaction"`)
     - `messages_digested: usize`
     - `thinking: Option<String>`
     - `action_taken: String` (e.g. `"none (on track)"`, `"send_message (poke)"`, `"interrupt"`)
     - `tool_calls: Vec<ToolCall>`
     - `duration_ms: u64`
     - `created_at: DateTime<Utc>`
   - Add new `SystemEvent` variants in `mahcode-core/src/event.rs` if needed:
     - `OverseerRunCompleted { session_id: SessionId, recipe: String, action_taken: String, duration_ms: u64 }`
     - `OverseerActionTaken { session_id: SessionId, recipe: String, action: String }`

3. **Overseer Engine (`OverseerEngine`):**
   - Config:
     - `enabled: bool` (default `false`)
     - `active_recipes: Vec<String>`
     - `workspace_root: PathBuf`
   - Fields:
     - `config: OverseerConfig`
     - `recipes: HashMap<String, OverseerRecipe>`
     - `provider: Arc<dyn LlmProvider>`
     - `tools: ToolRegistry`
     - `event_bus: EventBus`
     - `run_history: Arc<RwLock<Vec<OverseerRunRecord>>>` (in-memory ring buffer for UI & debug inspection)
   - Methods:
     - `load_recipes(&mut self) -> Result<(), AgentError>` (loads from `<workspace>/.mahcode/overseer/*.md`)
     - `evaluate_recipe(&self, session: &Session, recipe_name: &str, trigger: &str, cancel_token: CancellationToken) -> Result<OverseerRunRecord, AgentError>`:
       - Slices the last `recipe.context_window` messages from `session.messages`.
       - Invokes `provider` with `recipe.prompt` as system instruction and the message slice.
       - Gathers thinking trace and any requested tool calls.
       - Executes authorized tool calls against `self.tools` (e.g. calling `send_message` or `interrupt`).
       - Records duration and constructs `OverseerRunRecord`.
       - Stores record in `run_history` and publishes `SystemEvent::OverseerRunCompleted` to `event_bus`.
       - Returns the record.
     - `get_history(&self, session_id: Option<&SessionId>) -> Vec<OverseerRunRecord>`
     - `start_background_listener(self: Arc<Self>, cancel_token: CancellationToken) -> JoinHandle<()>`:
       - Subscribes to `event_bus.subscribe()`.
       - Reacts to `TurnCompleted` (tracks message count for `watcher.md`).
       - Reacts to `CompactionCompleted` (triggers `onstop.md` poke check).
       - Reacts to `SessionIdle` or error (triggers `onstop.md`).

4. **Sibling Test File:** `crates/mahcode-agent/src/overseer_tests.rs`
   - Test recipe YAML frontmatter parser (frequency, context window, tools, prompt body).
   - Test scaffolding creates `.mahcode/overseer/<name>.md` with default contents.
   - Test `evaluate_recipe` with mock provider returning no tool calls ("none (on track)").
   - Test `evaluate_recipe` with mock provider invoking `send_message` poke tool call.
   - Test `evaluate_recipe` invoking `interrupt`.
   - Test run history inspection: records are stored, searchable by session ID, and include thinking trace and duration.
   - Test event bus receives `OverseerRunCompleted` when evaluation finishes.

5. **Crate Root Integration:** `crates/mahcode-agent/src/lib.rs`
   - `pub mod overseer;`
   - Re-exports: `OverseerConfig`, `OverseerRecipe`, `OverseerRunRecord`, `OverseerEngine`.
   - `#[cfg(test)] mod overseer_tests;`

6. **Ground Rules:**
   - Pure Rust (2024 edition).
   - Hard cap 1,000 lines per file; target 300–600 lines.
   - Separate test file `overseer_tests.rs`.
   - All gates pass: `cargo check --workspace`, `cargo test --workspace`, `cargo clippy --workspace --all-targets -- -D warnings`.
