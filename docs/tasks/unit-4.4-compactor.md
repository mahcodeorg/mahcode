# Task: Implement Unit 4.4 — Context Compactor & Checkpoint Engine

## Objective
Implement context compaction in `crates/mahcode-agent/src/compactor.rs` and its sibling tests in `crates/mahcode-agent/src/compactor_tests.rs`. This provides OpenCode-style buffer-based auto-compaction and manual `/compact` invocation. When context exceeds the token threshold or when manually requested, older conversation turns are synthesized into a structured `<conversation-checkpoint>` while preserving recent messages verbatim.

## Scope of Work

1. **Implementation File:** `crates/mahcode-agent/src/compactor.rs`
   - `CompactorConfig`:
     - `token_threshold: usize` (e.g. 100_000)
     - `keep_recent_messages: usize` (e.g. 10)
     - `custom_prompt: Option<String>`
   - `CompactionResult`:
     - `checkpoint: String`
     - `original_message_count: usize`
     - `compacted_message_count: usize`
     - `tokens_before: usize`
     - `tokens_after: usize`
   - Default Compaction System Prompt:
     ```text
     You are a context compaction engine. Summarize the preceding conversation into a structured checkpoint:
     <conversation-checkpoint>
     ### Objective & Current Goal
     Brief summary of the primary task.
     ### Constraints & Technical Decisions
     Key architectural decisions, rules, and constraints established.
     ### Completed Work & Verified Gates
     Units completed and verified test gates.
     ### Active State & Blockers
     Current in-flight unit, remaining tasks, or unresolved questions.
     </conversation-checkpoint>
     Be concise, highly accurate, and preserve critical paths and file references.
     ```
   - `ContextCompactor`:
     - `estimate_tokens(messages: &[Message]) -> usize` (heuristic or actual token usage)
     - `should_compact(messages: &[Message], config: &CompactorConfig) -> bool`
     - `compact(session: &mut Session, provider: Arc<dyn LlmProvider>, config: &CompactorConfig, cancel_token: CancellationToken) -> Result<CompactionResult, AgentError>`:
       - If message count <= `config.keep_recent_messages`: return early / nothing to compact.
       - Splits messages into:
         - Prefix (to be summarized): `0 .. messages.len() - keep_recent_messages`
         - Tail (preserved verbatim): `messages.len() - keep_recent_messages ..`
       - Calls `provider` with compaction prompt and prefix messages.
       - Replaces prefix in `session.messages` with a single synthetic checkpoint message:
         `Message::user("<conversation-checkpoint>...</conversation-checkpoint>")` (or system).
       - Appends preserved tail messages.
       - Emits `SystemEvent` / publishes to event bus if available.
       - Returns `CompactionResult`.

2. **Sibling Test File:** `crates/mahcode-agent/src/compactor_tests.rs`
   - Test `should_compact` returns false below threshold and true above threshold.
   - Test `compact` replaces prefix with checkpoint while preserving exact tail messages.
   - Test custom prompt overrides default compaction prompt.
   - Test short history (< keep_recent_messages) does not drop messages.
   - Test cancellation token aborts compaction.
   - Test structured `<conversation-checkpoint>` format parsing.

3. **Crate Root Integration:** `crates/mahcode-agent/src/lib.rs`
   - `pub mod compactor;`
   - Re-exports: `CompactorConfig`, `CompactionResult`, `ContextCompactor`.
   - `#[cfg(test)] mod compactor_tests;`

4. **Ground Rules:**
   - Pure Rust (2024 edition).
   - Hard cap 1,000 lines per file; target 300–500 lines.
   - Separate test file `compactor_tests.rs`.
   - All gates pass: `cargo check --workspace`, `cargo test --workspace`, `cargo clippy --workspace --all-targets -- -D warnings`.
