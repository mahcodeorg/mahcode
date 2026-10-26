# Task: Implement Unit 4.2 — Session Runner Step Loop

## Objective
Implement `SessionRunner` in `crates/mahcode-agent/src/runner.rs` and its sibling tests in `crates/mahcode-agent/src/runner_tests.rs`. The runner coordinates the multi-turn agent loop: assembling context, streaming from the LLM provider via `StreamAccumulator`, publishing real-time events (`ThinkingDelta`, `TokenDelta`, `ToolStarted`, `ToolCompleted`) to the `EventBus`, executing tool calls (sequentially or in parallel via tokio), appending messages to `Session`, and terminating on completion, interactive questions, cancellation, or max-step limits.

## Scope of Work

1. **Implementation File:** `crates/mahcode-agent/src/runner.rs`
   - `RunnerConfig`:
     - `max_steps: usize` (default 50)
     - `parallel_tool_execution: bool` (default true)
   - `TurnResult` enum:
     - `Completed { final_message: Message, steps: usize, total_usage: TokenUsage }`
     - `QuestionAsked { question_tool_call: ToolCall, steps: usize }`
   - `SessionRunner`:
     - Fields:
       - `session: Session` (or internal mutable session state)
       - `provider: Arc<dyn LlmProvider>`
       - `tools: ToolRegistry`
       - `event_bus: EventBus`
       - `context_assembler: ContextAssembler`
       - `config: RunnerConfig`
     - Constructor: `new(session, provider, tools, event_bus, context_assembler, config)`
     - Methods:
       - `session(&self) -> &Session`
       - `session_mut(&mut self) -> &mut Session`
       - `run_turn(&mut self, user_input: Option<&str>, cancel_token: CancellationToken) -> Result<TurnResult, AgentError>`
       - Coordinates the step loop:
         1. Check `cancel_token.is_cancelled()` -> return `Err(AgentError::Cancelled)`
         2. If `user_input` is `Some`, append user message to session.
         3. Step loop until completion or max steps:
            a. Assemble context via `context_assembler.assemble(&self.session, &tool_defs)`
            b. Call `provider.complete_stream(&request)`
            c. Consume stream chunks via `StreamAccumulator`:
               - Accumulate content and thinking deltas.
               - Publish `SystemEvent::ThinkingDelta` and `SystemEvent::TokenDelta` to `event_bus`.
            d. Finalize assistant message with thinking trace and token usage.
            e. Append assistant message to `session.messages`.
            f. Check if assistant message requested tool calls:
               - If no tool calls: emit `SystemEvent::TurnCompleted` or step progress, and return `Ok(TurnResult::Completed { ... })`
               - If tool calls:
                 - Check if `question` tool was called: if so, return `Ok(TurnResult::QuestionAsked { ... })`
                 - For each tool call, emit `SystemEvent::ToolStarted`.
                 - Execute tools using `tools.execute(...)` with `ToolContext` passing `cancel_token`.
                   - If `config.parallel_tool_execution && tool_calls.len() > 1`: execute concurrently via `futures::future::join_all` / `tokio::spawn`.
                   - Otherwise execute sequentially.
                 - For each result, emit `SystemEvent::ToolCompleted` (or `ToolFailed`).
                 - Append tool result message (`Message::tool(...)`) to `session.messages`.
                 - Check `step_count >= config.max_steps` -> return `Err(AgentError::MaxStepsExceeded(step_count))`.

2. **Sibling Test File:** `crates/mahcode-agent/src/runner_tests.rs`
   - Uses a `MockProvider` implementing `LlmProvider` to author deterministic unit tests:
     1. Text-only response completes in 1 step.
     2. Tool calling chain: Turn 1 calls tool -> tool executes -> Turn 2 responds with final answer.
     3. Parallel tool execution: Multiple tools executed concurrently.
     4. Interactive question tool calling returns `TurnResult::QuestionAsked`.
     5. Cancellation token aborts mid-stream or between steps with `AgentError::Cancelled`.
     6. Max steps boundary returns `AgentError::MaxStepsExceeded`.
     7. Verifies `EventBus` receives thinking deltas, token deltas, and tool lifecycle events.

3. **Crate Root Integration:** `crates/mahcode-agent/src/lib.rs`
   - `pub mod runner;`
   - Re-exports: `RunnerConfig`, `SessionRunner`, `TurnResult`.
   - `#[cfg(test)] mod runner_tests;`

4. **Ground Rules:**
   - Pure Rust (2024 edition).
   - Hard cap 1,000 lines per file; target 300–500 lines.
   - Sibling test file `runner_tests.rs`, never inline at the bottom of `runner.rs`.
   - All gates pass:
     `cargo check --workspace`
     `cargo test --workspace`
     `cargo clippy --workspace -- -D warnings`
