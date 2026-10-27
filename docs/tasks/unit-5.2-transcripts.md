# Task: Implement Unit 5.2 — Structured JSONL Transcript Engine

## Objective
Implement append-only structured JSON Lines (JSONL) transcript logging in `crates/mahcode-server/src/transcript.rs` with its sibling tests in `crates/mahcode-server/src/transcript_tests.rs`. This records full step trajectories (prompts, thinking traces, tool executions, token metrics) and overseer evaluation histories to disk (`<session_id>.jsonl` and `<session_id>.overseer.jsonl`).

## Scope of Work

1. **Implementation File:** `crates/mahcode-server/src/transcript.rs`
   - `TranscriptEntry`:
     - `step_index: usize`
     - `timestamp: DateTime<Utc>`
     - `role: Role`
     - `content: String`
     - `thinking: Option<String>`
     - `tool_calls: Vec<ToolCall>`
     - `token_usage: Option<TokenUsage>`
     - `duration_ms: Option<u64>`
   - `TranscriptManager`:
     - Field: `base_dir: PathBuf`
     - Constructor: `new(base_dir: impl Into<PathBuf>) -> Self`
     - Methods:
       - `session_path(&self, session_id: &SessionId) -> PathBuf`
       - `overseer_path(&self, session_id: &SessionId) -> PathBuf`
       - `append_step(&self, session_id: &SessionId, entry: &TranscriptEntry) -> Result<(), ServerError>`
         - Opens `<session_id>.jsonl` in append mode (creating directory if needed).
         - Serializes entry to single JSON line + `\n`.
       - `read_steps(&self, session_id: &SessionId, limit: Option<usize>) -> Result<Vec<TranscriptEntry>, ServerError>`
         - Reads lines from `<session_id>.jsonl`.
         - If file does not exist, returns empty `Vec`.
         - Respects `limit` (returns last N entries if specified).
       - `append_overseer_run(&self, session_id: &SessionId, record: &OverseerRunRecord) -> Result<(), ServerError>`
         - Opens `<session_id>.overseer.jsonl` in append mode.
         - Serializes record to single JSON line + `\n`.
       - `read_overseer_runs(&self, session_id: &SessionId, limit: Option<usize>) -> Result<Vec<OverseerRunRecord>, ServerError>`
         - Reads lines from `<session_id>.overseer.jsonl`.
         - If file does not exist, returns empty `Vec`.

2. **Sibling Test File:** `crates/mahcode-server/src/transcript_tests.rs`
   - Test directory creation on first append.
   - Test appending multiple steps and reading them back preserving order.
   - Test `read_steps` on non-existent file returns empty vector.
   - Test limit parameter returns only the last N entries.
   - Test appending and reading overseer run records.
   - Test corrupted JSON line handling (skips or returns clear error).

3. **Crate Root Integration:** `crates/mahcode-server/src/lib.rs`
   - `pub mod transcript;`
   - Re-exports: `TranscriptEntry`, `TranscriptManager`.
   - `#[cfg(test)] mod transcript_tests;`

4. **Ground Rules:**
   - Pure Rust (2024 edition).
   - Hard cap 1,000 lines per file; target 200–400 lines.
   - Sibling test file `transcript_tests.rs`.
   - All workspace gates pass: `cargo check --workspace`, `cargo test --workspace`, `cargo clippy --workspace --all-targets -- -D warnings`.
