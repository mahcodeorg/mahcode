# AGENTS.md — Rules for AI Agents Working in `mahcode`

**Language:** Pure **Rust** (2024 edition).
**Core Mission:** Build `mahcode` — a high-performance, maintainable coding agent harness and terminal workspace.
**Architectural Baseline:** Replicate **OpenCode**'s clean agent session model and battle-tested tooling, while borrowing and modernizing the best terminal UI (TUI) and markdown rendering concepts from **J-Code** without its monolithic anti-patterns.

---

## 1. Autonomy Directive (Standing Rule)

**Never pause. Never stop. Never ask for routine permission.**
Operate with full autonomy:
- Complete the planned work unit.
- Run the required gates (`cargo check`, `cargo test`, `cargo clippy`).
- Record state changes in [STATE.md](file:///Users/nc/work/mahcode/docs/STATE.md).
- Commit the completed unit cleanly and proceed to the next unit.
- Only stop or ask the user if there is an irreconcilable ambiguity or external blocker (e.g. missing API keys or external environment failures).

---

## 2. Coding & Architectural Ground Rules

### A. File Length & Separation of Concerns (Hard Rules)
1. **Absolute Maximum File Size: 1,000 lines.** No file in the repository may exceed 1,000 lines under any circumstance.
2. **Preferred Target: 200 – 400 lines per file.** If any file begins approaching 500 lines, immediately break it down into cohesive submodules.
3. **Mandatory Separation of Tests from Implementation:**
   - **Never** put massive unit/integration test suites at the bottom of the implementation file.
   - For unit tests, use a sibling test module (e.g., `src/edit.rs` + `src/edit_tests.rs` or `src/edit/tests.rs`).
   - For integration tests, place them under `tests/` in the crate root.
4. **Workspace Balance:**
   - Avoid J-Code's ~90 micro-crates anti-pattern.
   - Avoid giant single-crate monoliths.
   - Maintain a balanced workspace of ~5–6 focused crates:
     - `mahcode-core`: Shared protocols, session models, event bus, errors, tool traits.
     - `mahcode-tools`: OpenCode-equivalent tooling (`read`, `write`, `edit`, `patch`, `shell`, `glob`, `grep`, `subagent`, `question`, `todo`, etc.).
     - `mahcode-provider`: Unified LLM client (Anthropic, OpenAI, Gemini, OpenRouter) with SSE streaming.
     - `mahcode-agent`: Session runner loop, step coordinator, context management/compaction, subagent manager.
     - `mahcode-tui`: Terminal UI, markdown rendering, syntax highlighting, layout widgets.
     - `mahcode-cli`: CLI binary entry point, arguments, config.

### B. Agent & Session Paradigm: OpenCode Hierarchy (No Swarms)
- **Say NO to complex swarm graphs:** Do not introduce peer-to-peer gossip swarms, complex task DAGs, or custom swarm channels.
- **Hierarchical Subagents:** The primary chat session is the user workspace. When specialized or background work is required, the agent calls the `subagent` tool.
- **Subagent Lifecycle:**
  - A subagent is a child session with its own isolated message context.
  - Can execute **foreground** (synchronous return of findings) or **background** (asynchronous job reporting back to the parent session inbox upon completion).
  - Subagent sessions in the UI are **view-only/inspectable**: the user can observe logs and tool execution, but direct user input belongs strictly to the parent conversation.

### C. Agent Definition & Discovery
- Specialized agents (e.g. `coder`, `reviewer`, `front-end`, `detective`) are defined as markdown files with YAML frontmatter headers (similar to OpenCode / J-Code).
- Discovery paths:
  1. System/Global: `~/.config/mahcode/agents/*.md`
  2. Project Local: `.mahcode/agents/*.md`
- When a subagent is requested, the system parses the YAML header for:
  - `name`, `description`, `model` (optional default override), `tools` (allowed tool list), `system_prompt`.

### D. TUI & Visual Fidelity (Design Matters)
- Terminal UI aesthetics are a **top priority**.
- Replicate the polish of OpenCode:
  - Precise borders and padding (no misaligned edges or clipping).
  - Subtle status spinners and live token/elapsed time metrics.
  - Beautiful syntax-highlighted markdown code blocks via Syntect.
  - Distinct visual cards for tool invocations (showing tool name, brief arguments, and collapsible outputs).
  - Clear visual indicator when subagents are active, allowing inspection without cluttering the main transcript.

---

## 3. Delivery & Verification Pipeline

Every unit of work must follow this discipline:

```text
[Plan Unit] -> [Implement (<400 lines/file)] -> [Separate Test File] -> [Run Gates] -> [Update STATE.md] -> [Commit]
```

### Mandatory Gates
Before marking any work unit complete or committing:
1. `cargo check --workspace` (Zero compilation errors or dangling references)
2. `cargo test --workspace` (All tests passing)
3. `cargo clippy --workspace -- -D warnings` (Zero lints or warnings)
4. Line count check: `find . -name "*.rs" -exec wc -l {} +` (No file > 1,000 lines)

### Commit Discipline
- Commit after **every single unit**.
- Conventional commit format: `feat(<crate>): <description> (Phase N Unit M)`.
- Never accumulate uncommitted completed work.
- Always keep [STATE.md](file:///Users/nc/work/mahcode/docs/STATE.md) in sync with git.
