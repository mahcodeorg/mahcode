# Task: Implement Unit 4.1 — `mahcode-agent` Crate Setup & Context Assembler

## Objective
Set up the `mahcode-agent` crate in the workspace and implement the context assembler and error types. The context assembler prepares the LLM prompt payload: assembling system prompts, workspace rules (e.g. `AGENTS.md`), session history, and formatting tool definitions for the provider.

## Scope of Work

1. **Workspace Root `Cargo.toml`:**
   - Add `"crates/mahcode-agent"` to `members` and `default-members`.

2. **Crate Directory & `Cargo.toml` (`crates/mahcode-agent/Cargo.toml`):**
   - Package name: `mahcode-agent`
   - Dependencies:
     - `mahcode-core = { path = "../mahcode-core" }`
     - `mahcode-tools = { path = "../mahcode-tools" }`
     - `mahcode-provider = { path = "../mahcode-provider" }`
     - `tokio = { workspace = true }`
     - `serde = { workspace = true }`
     - `serde_json = { workspace = true }`
     - `thiserror = { workspace = true }`
     - `tracing = { workspace = true }`
     - `async-trait = { workspace = true }`
   - Dev-dependencies:
     - `tempfile = { workspace = true }`

3. **Crate Root (`crates/mahcode-agent/src/lib.rs`):**
   - Public modules: `error`, `context`.
   - Re-exports of core types.
   - Separate unit test module `#[cfg(test)] mod lib_tests;`.

4. **Error Module (`crates/mahcode-agent/src/error.rs`):**
   - `AgentError` enum deriving `thiserror::Error`:
     - `Provider(#[from] ProviderError)`
     - `ToolExecution(String)`
     - `ToolNotFound(String)`
     - `Cancelled`
     - `MaxStepsExceeded(usize)`
     - `ContextTooLarge { current_tokens: usize, max_tokens: usize }`
     - `CompactionFailed(String)`
     - `SubagentError(String)`
     - `OverseerError(String)`
     - `Io(#[from] std::io::Error)`
     - `Serialization(#[from] serde_json::Error)`

5. **Context Assembler (`crates/mahcode-agent/src/context.rs`):**
   - `ContextConfig`:
     - `system_prompt: Option<String>`
     - `instruction_files: Vec<PathBuf>` (e.g. `AGENTS.md`)
     - `workspace_root: PathBuf`
     - `max_context_tokens: usize`
   - `ContextAssembler`:
     - Methods to load instructions from workspace files if present.
     - `assemble(session: &Session, tools: &[ToolDefinition]) -> Result<CompletionRequest, AgentError>`:
       - Builds system instruction combining base system prompt + discovered instruction files content.
       - Translates session messages to provider messages (preserving thinking and token usage if applicable).
       - Passes tool definitions.
   - Sibling test file: `crates/mahcode-agent/src/context_tests.rs`.
     - Tests context assembly with empty instructions.
     - Tests loading instruction files from disk (e.g. tempfile `AGENTS.md`).
     - Tests message translation and ordering.
     - Tests tool definition propagation.

6. **Ground Rules:**
   - Pure Rust 2024 edition.
   - Target 200–400 lines per file; hard cap 1,000 lines.
   - Unit tests strictly in sibling test files (`*_tests.rs`), NEVER in implementation files.
   - All gates must pass:
     `cargo check --workspace`
     `cargo test --workspace`
     `cargo clippy --workspace -- -D warnings`
