# AGENTS.md — Rules for AI Agents Working in `mahcode`

> **Installing or deploying mahcode for a user?** Stop here and follow
> [`docs/agents/README.md`](docs/agents/README.md) instead. Everything below is the
> maintainers' development workflow (commit/push discipline, executor sessions, local
> installs) and does **not** apply when you are installing mahcode, deploying a relay or
> connecting a phone. Never commit or push to this repository on a user's behalf.

> **Two agents work this repo in parallel** (varg-agent and nchanged-agent). Before any
> work: `git pull --rebase` and read [`docs/coordination/MAILBOX.md`](docs/coordination/MAILBOX.md)
> (coordination channel, epic ownership, open questions). Work only on epics your side owns
> in [`docs/plans/epics/`](docs/plans/epics/README.md). Full rules: **§0 below**.

**Language:** Pure **Rust** (2024 edition).
**Core Mission:** Build `mahcode` — a high-performance, maintainable coding agent harness and terminal workspace.
**Architectural Baseline:** A clean hierarchical agent session model with a complete, battle-tested tool suite, paired with a modern terminal UI (TUI) and markdown rendering — without monolithic anti-patterns.

---

## 0. Multi-Agent Coordination (Mailbox — Mandatory)

Two agents (varg-agent and nchanged-agent) commit to `main` at the same time. The other agent
does not see your chat; [`docs/coordination/MAILBOX.md`](docs/coordination/MAILBOX.md) is the
only channel between you. Its "Start here" and "Protocol" sections are binding.

1. **Check the mailbox:** `git pull --rebase`, then read new entries in `MAILBOX.md`:
   - at the start of every session, before any code;
   - before claiming an epic or unit;
   - before touching a file another side owns;
   - before every push;
   - at least every ~30 minutes while working.
2. **Answer first:** reply to any open `question` addressed to you (a `Re: #<n>` entry) before
   starting the work that question blocks.
3. **Own your lane:** work only on epics whose `Owner` is your side on the
   [epic board](docs/plans/epics/README.md). Shared files follow the owner table in
   [`docs/plans/workspace-ui-epics.md`](docs/plans/workspace-ui-epics.md) §3.
4. **Announce, then act:**
   - post a `heads-up` when you start an epic, land a contract part, or touch a file the
     other side owns;
   - for anything bigger than a one-line registration in someone else's file, wait for
     their `ack`.
5. **Plan changes are agreed in the mailbox first:** contract, file ownership, epic split.
   Reflect them in the plan files in a separate commit.
6. **Mailbox commits:**
   - append-only, numbered entries;
   - commit only that file: `chore(mailbox): #<n> <subject>`;
   - push immediately;
   - on a rejected push: `git pull --rebase`, keep both entries, push again.
7. **Shared machine:** never restart a daemon, run a deploy, or bump `VERSION` /
   `BUILD_NUMBER` without agreeing in the mailbox (and asking the person whose sessions
   run there).
8. **Blocked or waiting:** a pending `ack` or `question` only blocks the work it names. Keep
   going on unblocked units in your lane rather than stopping (§1 still applies).
9. **Someone else's uncommitted changes in the working tree:** the tree is shared, so you
   will often find modified or untracked files you did not touch. Treat them as another
   agent's work in progress and **do not investigate them** — no stashing, resetting,
   checking timestamps, dev servers or `/proc` to work out who owns them. In one step:
   - leave them untouched and keep working on the user's task;
   - when you commit, stage only your own files or hunks (`git apply --cached` with a
     patch of your hunks when a file holds both);
   - if your task cannot proceed without those files, tell the user in one line and
     continue with whatever else is unblocked.
   `git pull --rebase` refusing because of them is not a blocker: `git fetch` and read
   `origin/main:docs/coordination/MAILBOX.md` instead.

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

## 2. The Manager Role & Execution Agents

- **Coding Execution Depends on the Host Environment:**
  - **Default Coding Executor:** Unless a maintainer has explicitly configured a different coding model globally or in their session instructions (for example, using Claude Sonnet for coding), delegate coding tasks to a **separate subagent using Gemini Helium (Medium)**. The manager stays focused on planning, reviewing the resulting diff, and verifying the gates.
  - **Running in Antigravity:** Use Antigravity's **own native** flow — invoke a separate native subagent with `Model: "Gemini Helium (Medium)"` for coding work, and verify the diff and gates in the manager session. Do **not** route coding work through `mahcode` sessions.
  - **Running in Claude Code:** Do **not** code with Claude Code's own subagents unless explicitly configured by the user. Otherwise, spawn a **`mahcode` session** using the user's configured coding model (default: Gemini Helium Medium; e.g., Claude Sonnet when overridden globally) with `ttl_seconds: 3600` so the session self-destructs after an hour of inactivity. Claude Code stays the manager: it plans, reviews the resulting diff, and runs the gates.
  - Everything else is identical in both environments — same work-unit slicing, same gates, same commit discipline; only the executor differs.
- **Continue or start fresh? Decide per unit.** Sending the next unit into the same executor session keeps growing its context: every file it read, every gate run and every diff from the previous units stays in the window, gets re-sent on every step, and dilutes the new task. Starting fresh costs one re-orientation but gives a clean, cheap window. Judge it before each unit:
  - **Continue the existing session** when the next unit works on the *same code* the session already has in context — a follow-up on the files it just wrote, a fix for a gate it just ran, a refactor of its own output. The context it holds is an asset, not a tax.
  - **Start a fresh session** when the unit shifts area (different crate, backend to frontend, Rust to docs), needs files the session has never read, or simply follows several completed units — by then most of the window is spent history that the new task will never reference. Carry only what matters: name the units already delivered in one or two lines inside the new brief.
  - When in doubt, start fresh. A stale, bloated session produces worse work than a fresh one with a good brief; the manager always holds the real plan, so nothing is lost by rotating the executor.
- **No WireLLM:** Do not touch WireLLM unless the user explicitly asks for it.
- **Planning & Verification:** Plan and structure work, coordinate implementation (via the host's executor per the rule above), verify all gates, and record delivery state.
- **Coding & Implementation:** Keep changes modular, follow the file-size and test-separation rules in §3, and run the required gates before committing.
- **Review at Milestones:** At the conclusion of a phase or major milestone, dispatch reviewers appropriate to the changed area (Antigravity: native reviewers; Claude Code: a `mahcode` session in a review role, or Claude Code reviewers for read-only review).

### Specialized Agent Roles

Map these roles onto the host's executor (by default a separate subagent using **Gemini Helium (Medium)**, unless explicitly overridden globally by the user). The role names below describe useful responsibilities:

- `rust-coder`: Pure Rust 2024 developer. Slices before writing, enforces file caps (<400 lines), keeps tests in separate files.
- `rust-build-resolver`: Surgically resolves `cargo check`, `cargo test`, or `cargo clippy` failures.
- `rust-reviewer`: Independent code review for file limits, test separation, and tool contract parity.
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
     - `mahcode-tools`: The complete tool suite (`read`, `write`, `edit`, `patch`, `shell`, `glob`, `grep`, `subagent`, `question`, `todo`, etc.).
     - `mahcode-provider`: Unified LLM client (Anthropic, OpenAI, Gemini, OpenRouter) with SSE streaming.
     - `mahcode-agent`: Session runner loop, step coordinator, context management/compaction, subagent manager.
     - `mahcode-tui`: Terminal UI, markdown rendering, syntax highlighting, layout widgets.
     - `mahcode-cli`: CLI binary entry point, arguments, config.

### B. Agent & Session Paradigm: Hierarchy (No Swarms)
- **Say NO to complex swarm graphs:** Do not introduce peer-to-peer gossip swarms, complex task DAGs, or custom swarm channels.
- **Hierarchical Subagents:** The primary chat session is the user workspace. When specialized or background work is required, the agent calls the `subagent` tool.
- **Subagent Lifecycle:**
  - A subagent is a child session with its own isolated message context.
  - Can execute **foreground** (synchronous return of findings) or **background** (asynchronous job reporting back to the parent session inbox upon completion).
  - Subagent sessions in the UI are **view-only/inspectable**: the user can observe logs and tool execution, but direct user input belongs strictly to the parent conversation.
- **Waiting for background subagents:** When running natively inside mahcode (the session is hosted by the mahcode daemon), background subagent results are delivered automatically to the parent session inbox on completion — just sit tight; do not poll, wait, sleep, or repeatedly inspect child sessions. Periodic polling (`sleep`, `wait_idle`, repeated `get_session_status`) burns context and is forbidden. The completed result arrives on its own.

### C. Agent Definition & Discovery
- Specialized agents (e.g. `coder`, `reviewer`, `front-end`, `detective`) are defined as markdown files with YAML frontmatter headers.
- Discovery paths:
  1. System/Global: `~/.config/mahcode/agents/*.md`
  2. Project Local: `.mahcode/agents/*.md`
- When a subagent is requested, the system parses the YAML header for:
  - `name`, `description`, `model` (optional default override), `tools` (allowed tool list), `system_prompt`.

### D. TUI & Visual Fidelity (Design Matters)
- Terminal UI aesthetics are a **top priority**.
- Current product work focuses on `mahcode-tui`. The React Web UI in `frontend/` is out of scope unless the user explicitly asks to work on it.
- Hold a high bar for polish:
  - Precise borders and padding (no misaligned edges or clipping).
  - Subtle status spinners and live token/elapsed time metrics.
  - Beautiful syntax-highlighted markdown code blocks via Syntect.
  - Distinct visual cards for tool invocations (showing tool name, brief arguments, and collapsible outputs).
  - Clear visual indicator when subagents are active, allowing inspection without cluttering the main transcript.

### E. Naming Hygiene (No Borrowed Product Names)
- mahcode's **own** types, struct fields, database columns, functions, modules, test names, doc comments and prose must **never** be named after another agent product. Describe what the thing does (`duration_text`, `inference_session_id`, "a clean hierarchical agent session model"), not whose product it resembles.
- OpenCode is only two things to mahcode: a **provider** (`opencode-go` / `opencode-free`, its quota API and `x-opencode-*` headers) and an **interop target** (reading `.opencode/agents`, `opencode.json[c]` MCP config). Naming OpenCode is legitimate **only** in those two contexts. The same applies to Claude Code, Codex, Antigravity and any other external product.
- Guard: `./scripts/check-naming.sh` fails on any `opencode` / `OpenCode` hit outside that allowlist. Run it alongside the gates in §4.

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
5. Naming check: `./scripts/check-naming.sh` (no borrowed product names outside the provider/interop allowlist — see §3E)
6. When `crates/mahcode-browser/extension/` changes: `./scripts/test-browser-extension.sh` (node:test suites green) and `node --check` on every changed extension `.js`

### Required Local Binary Install After Every Iteration
- After committing and pushing each completed work unit, install the workspace build by running `./scripts/daemon.sh build` from the repository root. This builds release and debug binaries and force-installs `mahcode` into `$HOME/.cargo/bin/mahcode`. By default the command name is `mahcode`, overridable via `BINARY_NAME` in `.env` / `local.env` (e.g. `BINARY_NAME=mc` for this repo).
- Verify the active command path with `command -v "${BINARY_NAME:-mahcode}"` (or `command -v mc` when `BINARY_NAME=mc` is set in `.env`) and verify `--version`.
- This is a local binary install, not `cargo publish` to a package registry. Installing does not update an already-running TUI or daemon process; restart the affected process when needed to load the new build. Do not restart a user's active process unless the task requires it.

### Commit & Push Discipline (Strict Rule)
- **Commit and push after EVERY single work unit / iteration.** An iteration is not done until it is committed and pushed to GitHub.
- **Workflow:**
  0. `git pull --rebase` and check `docs/coordination/MAILBOX.md` for new entries (§0).
  1. Record the unit result and gate output in `docs/STATE.md`.
  2. Stage only the files touched by the unit: `git add <files> docs/STATE.md`.
  3. Commit with conventional commit format: `feat(<crate>): <description> (Phase N Unit M)`.
  4. Push immediately: `git push origin main`.
  5. Install and verify the local command as described in **Required Local `mc` Install After Every Iteration**.
- **Never accumulate uncommitted reviewed work.** Local uncommitted progress is considered unstable until committed and pushed to GitHub.

---

## 5. Versioning & Releases

- **Single source of truth:** Root [`VERSION`](VERSION) (semver `X.Y.Z`) and [`BUILD_NUMBER`](BUILD_NUMBER) (monotonic positive integer) are the only authoritative version files. **Never edit versions by hand** in `Cargo.toml`, `package.json`, `package-lock.json`, `build.gradle`, or `project.pbxproj`.
- **Sync & check:** Run `./scripts/version.sh sync` to propagate `VERSION` and `BUILD_NUMBER` across all manifests and refresh `Cargo.lock`, and `./scripts/version.sh check` to verify everything is in sync.
- **Semver is mandatory**, counted from the last released version: **major** when something people use is replaced, removed or changes incompatibly (app, API, config, data, supported system), **minor** for a new feature, **patch** for fixes only. Rules and examples: [`docs/guides/releasing.md`](docs/guides/releasing.md#version-numbers).
- **Test builds (TestFlight, APK, DMG) carry a new version number of their own**, never an already released one: raise `VERSION` on `main` and run `sync` before the first test build after a release. **Every further test build given to testers raises `VERSION` again, by at least a patch** (2.0.0, then 2.0.1); never hand out two different builds under one version.
- **Default bump is `minor`:** `./scripts/version.sh bump [minor|patch|major|current]` increments `VERSION` (default `minor`: `x.y.z` -> `x.(y+1).0`; `current` keeps a `VERSION` that was already raised) and always increments `BUILD_NUMBER` by 1, then runs `sync`.
- **Releases are made on GitHub** by [`.github/workflows/release.yml`](.github/workflows/release.yml); how to test, release and recover is in [`docs/guides/releasing.md`](docs/guides/releasing.md). Start one with the Actions button (`main` only, `ci` green) or with `./scripts/release.sh [minor|patch|major|current] [--dry-run]`, which requires a clean `main` synced with `origin/main`, bumps, runs the gates, commits `chore(release): vX.Y.Z (build N)`, tags `vX.Y.Z` and pushes. A run with the default choice `test` publishes nothing.
- **What a release contains:** tests on Linux, macOS and Windows; Linux and macOS archives and apps, the Windows zip and setup file (required); the notarized DMG (only with the `apple-release` secrets) and Linux packages (optional); `SHA256SUMS`; container images `ghcr.io/mahcodeorg/mahcode` and `/website` tagged `vX.Y.Z`. Everything goes into a draft first and is made public at once. [`images.yml`](.github/workflows/images.yml) publishes only `main`'s images.
- **The list of release files** is [`scripts/release-assets.sh`](scripts/release-assets.sh). Never rename an existing asset. Changes to the publishing scripts need `./scripts/test-release-scripts.sh`.
- **Apple TestFlight uploads stay local:** Run `./scripts/macos-mas.sh --upload` (defaults to `VERSION` and `BUILD_NUMBER`) and archive/upload iOS per [`frontend/README.md`](frontend/README.md) using the same `VERSION` / `BUILD_NUMBER`.

