# Phase 1 Plan: Workspace Skeleton & Core Domain (`mahcode-core`)

Status: **APPROVED & IN EXECUTION**  
Owning Specs: `AGENTS.md`, `docs/planning/00-roadmap.md`, `docs/planning/01-architecture-spec.md`  

---

## 1. Goal and Scope

Establish the fundamental Rust workspace and the `mahcode-core` crate. This crate defines the canonical protocols, domain models, event bus, tool execution traits, and lifecycle hook contracts that all other crates (`mahcode-tools`, `mahcode-agent`, `mahcode-provider`, `mahcode-server`, `mahcode-tui`) depend upon.

**Strict Architectural Invariants:**
1. Pure **Rust 2024 edition**.
2. **File Size Budget:** Target 200–400 lines per file. Hard cap: 1,000 lines.
3. **Mandatory Separation of Tests:** Unit test suites must live in sibling test files (`<module>_tests.rs`), never at the bottom of implementation files.
4. **Zero Compiler Warnings:** `cargo clippy --workspace -- -D warnings` must be green on every commit.

---

## 2. Work Units Breakdown

### Unit 1.1: Root Workspace & `mahcode-core` Skeleton
- **Files touched:**
  - `Cargo.toml` (root workspace)
  - `crates/mahcode-core/Cargo.toml`
  - `crates/mahcode-core/src/lib.rs`
- **Deliverables:**
  - Workspace configuration with member `crates/mahcode-core`.
  - Workspace dependency inheritance for `tokio`, `serde`, `serde_json`, `thiserror`, `anyhow`, `tracing`, `schemars`, `chrono`, `uuid`.
  - Root crate exports and basic compilation.
- **Gates:** `cargo check --workspace`

### Unit 1.2: Session, Message & Role Domain Models
- **Files touched:**
  - `crates/mahcode-core/src/model.rs`
  - `crates/mahcode-core/src/model_tests.rs`
- **Deliverables:**
  - Strongly typed `SessionId` and `MessageId` (UUID v4 wrapper with Serde support).
  - `Role`: `System`, `User`, `Assistant`, `Tool`.
  - `Message`: content, role, optional tool calls, timestamp.
  - `Session`: metadata, project path, parent session ID (for hierarchical subagents), status.
  - `ToolCall` and `ToolResult` structures.
  - Serialization / deserialization round-trip tests in `model_tests.rs`.
- **Gates:** `cargo check --workspace`, `cargo test --workspace`, `cargo clippy --workspace -- -D warnings`

### Unit 1.3: Event Bus & System Events
- **Files touched:**
  - `crates/mahcode-core/src/event.rs`
  - `crates/mahcode-core/src/event_tests.rs`
- **Deliverables:**
  - `SystemEvent` enum covering token streaming, tool execution lifecycle, subagent jobs, errors.
  - `EventBus` struct wrapping `tokio::sync::broadcast` for pub/sub decoupling of engine from UI.
  - Subscription and broadcasting unit tests in `event_tests.rs`.
- **Gates:** `cargo check --workspace`, `cargo test --workspace`, `cargo clippy --workspace -- -D warnings`

### Unit 1.4: Asynchronous Tool Trait & Execution Context
- **Files touched:**
  - `crates/mahcode-core/src/tool.rs`
  - `crates/mahcode-core/src/tool_tests.rs`
- **Deliverables:**
  - `AsyncTool` trait with `name()`, `description()`, `parameters_schema()` (via `schemars`), and async `execute(&self, input: Value, ctx: &ToolContext)`.
  - `ToolContext` providing execution working directory, session ID, and event bus transmitter.
  - `ToolRegistry` for registering and looking up tools by name.
  - Tests validating tool registration and schema output in `tool_tests.rs`.
- **Gates:** `cargo check --workspace`, `cargo test --workspace`, `cargo clippy --workspace -- -D warnings`

### Unit 1.5: Extensible Lifecycle Hooks System
- **Files touched:**
  - `crates/mahcode-core/src/hook.rs`
  - `crates/mahcode-core/src/hook_tests.rs`
- **Deliverables:**
  - `HookEvent` enum: `TurnStart`, `TurnEnd`, `AgentInterrupted`, `AgentTimedOut`, `AgentError`, `PreTool`, `PostTool`, `WatchdogTick`.
  - `HookDecision` enum: `Pass`, `BlockTool`, `ToolFeedback`, `InjectMessage`, `Slap`.
  - `HookRegistry` supporting async hook handlers.
  - Verification tests in `hook_tests.rs`.
- **Gates:** `cargo check --workspace`, `cargo test --workspace`, `cargo clippy --workspace -- -D warnings`

### Unit 1.6: Phase 1 Independent Review & Verification
- **Deliverables:**
  - Verify all files < 400 lines.
  - Verify all tests separate from implementation.
  - Verify all workspace gates green.
  - Produce `docs/planning/phase-01-core/REVIEW.md` and `VERIFICATION.md`.
