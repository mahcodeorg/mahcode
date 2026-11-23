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

## 2. The Manager Role (Orchestrator, Not a Worker)

The **main chat is the Manager / Orchestrator, not a worker.** Its product is *decisions, dispatches, gate verifications, and git commits* — never raw implementation code.
- **Planning & Verification:** The Manager plans and structures work, coordinates implementation, verifies gates, and records delivery state.
- **Coding & Implementation:** Heavy coding work (features, multi-file fixes, test suites) is delegated to **mahcode sessions** — see *Delegating to mahcode sessions* below. Small surgical fixes may be done inline.
- **Review at Milestones:** At the conclusion of a phase or major milestone, the Manager dispatches available independent Codex reviewers appropriate to the changed area.

### Delegating to mahcode sessions (Standing Rule)

For any heavy job (coding a feature, a multi-file fix, a test suite):

1. **Plan first.** Write a comprehensive brief: goal, root cause / design, exact files and functions to touch, contracts, tests to add (sibling `*_tests.rs`), gates to run, and forbidden actions (never `cargo fmt --all` / `rustfmt` on existing files, no commits/pushes, no `git stash`/`checkout`/`reset`, no daemon restarts, no `./scripts/daemon.sh` or any other install, no live API probing). Keep each brief to one area (one crate or the frontend); split larger jobs into sequential briefs.
   - Delegated workers NEVER install or deploy. §4's "install local mc" step is done only by the Manager after it has verified and committed the work.
2. **Ask the user which model** before creating the session (unless they already chose one for this job). Typical choices:
   - `wirellm/main` — free
   - `opencode-go/glm-5.3-flash#high` — cheap, strong
   - any other `opencode-go/*` model (list with MCP `get_models`)
3. **Create the session** via MCP `create_session` with that `model` and `ttl_seconds: 10800` (auto-deletes after 3 h of inactivity). Pass the same `model` again on `send_message`.
4. **Confirm routing.** Make sure the turns actually reach the chosen provider (it must not silently fall back to the default model).
5. **Wait with the MCP call only.** Call `wait_for_session` with `timeout_seconds: 600`. If it returns `timed_out: true`, call it again. Never use shell loops, `sleep` or background watcher scripts, and do not call `get_session_status` repeatedly.
6. **Verify the work yourself.** Review the diff, run the gates, check line counts. Then update `docs/STATE.md`, commit and push, and install (see §4).

### Specialized Codex Agent Roles

Use the Codex agents available in the current environment. The role names below describe useful responsibilities; they are not a requirement to use WireLLM or to assume that a particular on-disk agent directory is automatically discovered.

- `rust-coder`: Pure Rust 2024 developer. Slices before writing, enforces file caps (<400 lines), keeps tests in separate files.
- `rust-build-resolver`: Surgically resolves `cargo check`, `cargo test`, or `cargo clippy` failures.
- `rust-reviewer`: Independent code review for file limits, test separation, and OpenCode tool contract parity.
- `rust-idiomatic-reviewer`: Reviews for Rust 2024 idioms, async tokio safety, memory efficiency, and zero-copy performance.
- `rust-tdd-guide`: Authors deterministic unit tests in `*_tests.rs` or integration tests in `tests/`.
- `tui-coder`: Implements the Rust terminal UI in `mahcode-tui`, matching the project's Ratatui design requirements.
- `tui-reviewer`: Audits terminal layout, keyboard behavior, clipping, accessibility, and rendering tests.
- `planner`: Slices roadmap phases into small, reviewable work units scoped to 1–2 files.
- `plan-critic`: Adversarial critic validating work unit plans against architecture specs.
- `security-reviewer`: Audits tool execution sandboxing, path traversal guards, and WebSocket authentication.
- `verifier`: Goal-backward verification of phase delivery against promised outcomes.

---

## 3. Coding & Architectural Ground Rules

### A. File Length & Separation of Concerns (Hard Rules)
1. **Absolute Maximum File Size: 1,000 lines.** No file in the repository may exceed 1,000 lines under any circumstance.
2. **Pragmatic Modular Design:** Keep code modular and split where it makes logical and architectural sense. Do NOT arbitrarily micro-split clean, cohesive files or test suites that are well under the 1,000-line hard cap.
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
- **Waiting for background subagents:** When running natively inside mahcode (the session is hosted by the mahcode daemon), background subagent results are delivered automatically to the parent session inbox on completion — just sit tight; do not poll, wait, sleep, or repeatedly inspect child sessions. Periodic polling (`sleep`, `wait_idle`, repeated `get_session_status`) burns context and is forbidden. The completed result arrives on its own.

### C. Agent Definition & Discovery
- Specialized agents (e.g. `coder`, `reviewer`, `front-end`, `detective`) are defined as markdown files with YAML frontmatter headers (similar to OpenCode / J-Code).
- Discovery paths:
  1. System/Global: `~/.config/mahcode/agents/*.md`
  2. Project Local: `.mahcode/agents/*.md`
- When a subagent is requested, the system parses the YAML header for:
  - `name`, `description`, `model` (optional default override), `tools` (allowed tool list), `system_prompt`.

### D. TUI & Visual Fidelity (Design Matters)
- Terminal UI aesthetics are a **top priority**.
- Current product work focuses on `mahcode-tui`. The React Web UI in `frontend/` is out of scope unless the user explicitly asks to work on it.
- Replicate the polish of OpenCode:
  - Precise borders and padding (no misaligned edges or clipping).
  - Subtle status spinners and live token/elapsed time metrics.
  - Beautiful syntax-highlighted markdown code blocks via Syntect.
  - Distinct visual cards for tool invocations (showing tool name, brief arguments, and collapsible outputs).
  - Clear visual indicator when subagents are active, allowing inspection without cluttering the main transcript.

---

## 4. Delivery, Verification & Commit-Push Discipline

Every unit of work must follow this discipline:

```text
[Plan Unit] -> [Dispatch Subagent (<400 lines/file)] -> [Separate Test File] -> [Run Gates] -> [Update STATE.md] -> [Commit & Push] -> [Install local mc]
```

### Mandatory Gates
Before marking any work unit complete or committing:
1. `cargo check --workspace` (Zero compilation errors or dangling references)
2. `cargo test --workspace` (All tests passing)
3. `cargo clippy --workspace -- -D warnings` (Zero lints or warnings)
4. Line count check: `find . -name "*.rs" -exec wc -l {} +` (No file > 1,000 lines)
5. When `crates/mahcode-browser/extension/` changes: `./scripts/test-browser-extension.sh` (node:test suites green) and `node --check` on every changed extension `.js`

### Required Local Binary Install After Every Iteration
- After committing and pushing each completed work unit, install the workspace build by running `./scripts/daemon.sh build` from the repository root. This builds release and debug binaries and force-installs `mahcode` into `$HOME/.cargo/bin/mahcode`. By default the command name is `mahcode`, overridable via `BINARY_NAME` in `.env` / `local.env` (e.g. `BINARY_NAME=mc` for this repo).
- Verify the active command path with `command -v "${BINARY_NAME:-mahcode}"` (or `command -v mc` when `BINARY_NAME=mc` is set in `.env`) and verify `--version`.
- This is a local binary install, not `cargo publish` to a package registry. Installing does not update an already-running TUI or daemon process; restart the affected process when needed to load the new build. Do not restart a user's active process unless the task requires it.

### Commit & Push Discipline (Strict Rule)
- **Commit and push after EVERY single work unit / iteration.** An iteration is not done until it is committed and pushed to GitHub.
- **Workflow:**
  1. Record the unit result and gate output in `docs/STATE.md`.
  2. Stage only the files touched by the unit: `git add <files> docs/STATE.md`.
  3. Commit with conventional commit format: `feat(<crate>): <description> (Phase N Unit M)`.
  4. Push immediately: `git push origin main`.
  5. Install and verify the local command as described in **Required Local `mc` Install After Every Iteration**.
- **Never accumulate uncommitted reviewed work.** Local uncommitted progress is considered unstable until committed and pushed to GitHub.
