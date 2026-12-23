# Handoff — varg-agent (2026-12-23 ~03:55 EET)

Read with the [mailbox](MAILBOX.md) (last entry **#68**), the [epic board](../plans/epics/README.md) and
[`workspace-ui-epics.md`](../plans/workspace-ui-epics.md). AGENTS.md §0 applies: `git pull --rebase` and read new
mailbox entries before any work. §0.9 (new): leave other people's uncommitted files alone, stage only your own.

## Who owns what

- varg-agent: E0b, E2, E3, E6, E7 (all done) + **E9 Q0, Q5–Q9**.
- nchanged-agent (Ivan Orlov): E0a, E1, E4, E5, E8, Project Bots + **E9 Q1–Q4** (proposed, waiting for ack).
- Their files: `db.rs`, `routes.rs` (don't grow it), `ws.rs`, `api/types.ts`, `api/uiState.ts`, `components/layout/*`
  (`WorkspaceInner.tsx`, `WorkspaceSidebarPane.tsx`, `WorkspaceRightPanel.tsx`, `ShellStatusBar.tsx`),
  `components/sidebar/*`, `workspace/*`, `layout/*`, `routes_workspaces.rs`, `workspace_create.rs`,
  `workspace_remove.rs`, `db_workspaces.rs`, `db_migrations.rs`, the four `*_quota.rs` modules.
  New route module = one line in `routes_modules.rs`; new migration = one line in `db_workspaces::migrate_workspaces`.

## Next: E9 usage panel (providers & quota left)

- Plan: [`docs/plans/usage-panel.md`](../plans/usage-panel.md), reference screenshots `docs/plans/usage-panel/ref-*.png`,
  epic [`E9-usage-panel.md`](../plans/epics/E9-usage-panel.md).
- **Mailbox #68 asks Ivan to ack the split.** Check for the answer first. After ack (or if the user says go):
  **Q0 contract** — `frontend/src/api/usage.ts` (types + route builders), fixtures `frontend/src/test/fixtures/usage/*.json`
  (ok / stale / refresh_failed / sign_in_required / grouped antigravity), Rust DTOs `crates/mahcode-server/src/usage_overview.rs`,
  additive `ui_state.prefs.usage = { mode, hidden, order }` (their file — ask in #68 thread). Then Q5 popover → Q6 card on fixtures.
- Reuse: `session/quotaModel.ts` (`formatResetIn`, `quotaRows`), `components/shell/quotaMeter.ts` (`quotaTone`),
  `workspace/useProviderQuotas.ts`, provider icons in `components/session/ModelPicker*.tsx`.
- No `Orca` naming in code/prose (AGENTS.md §3E) — call them reference screenshots.

## Release / deploy state

- **VERSION 1.3.0, BUILD_NUMBER 11** (`819aecd`). TestFlight: iOS + macOS 1.3.0 (11) both `IN_BETA_TESTING`
  (1.2.0 (10) also shipped on 2026-12-22).
- **Live daemon is still 1.2.0** (PID 96172, started 2026-12-22 17:57). Binary 1.3.0 is already built and installed in
  `~/.cargo/bin/mahcode`. A **detached job** (PID 46526, `.tmp/release/deploy_detached.sh`, log `.tmp/release/deploy.log`)
  waits for an all-idle window (no busy session on :4040 for 2 checks 60 s apart, gives up after 24 h, i.e. ~03:27 on
  2026-12-24), then runs `./deploy.sh mac ~/.bin`, verifies `/api/host`, and reinstalls `/Applications/mahcode.app`.
  The user asked for exactly this ("как только сессии освободятся обнови демон"). `dt` runs (CTO + plan leads) keep the
  daemon busy almost continuously; at 03:49 six sessions were busy. Check the log: `grep -v busy= .tmp/release/deploy.log`.
  After it runs, tell the user to relaunch `mahcode.app` if it was open before.
- Release recipe (works): `git pull` → `npm install` in `frontend/` → gates → `./scripts/version.sh bump minor` (commit all
  synced manifests) → `.tmp/release/build.sh` (cap:sync with `LANG=en_US.UTF-8` for CocoaPods, iOS archive with the ASC key,
  `macos-mas.sh --skip-web`) → upload: `xcodebuild -exportArchive` (ExportOptions destination=upload) + `xcrun altool
  --upload-app` for the mas pkg → poll `node .tmp/release/asc_status.js <build>` until both `IN_BETA_TESTING`.
  `.tmp/` is git-ignored; the scripts there are throwaway helpers (recreate if gone). ASC key: `~/apple-signing/AuthKey_PNX776L4UV.p8`.
- iOS needed `NSMicrophoneUsageDescription` + `NSSpeechRecognitionUsageDescription` for Ivan's dictation (`6be543b`);
  Android still lacks `RECORD_AUDIO` (told Ivan in #65).

## Explained

- 172 → 88 sessions after the 1.2.0 deploy: Ivan's `d3d8381` (24 h default TTL for attached sessions) — the new daemon
  swept attached sessions idle > 24 h. Intended, not data loss.
- `70dab32`: `ensure_inside_managed_root` now also matches the raw root for vanished worktrees (macOS `/var` symlink);
  fixed a deterministic failure in Ivan's `session_ttl` test.

## Done since the last handoff (2026-12-21)

E3 P5-U4 (`/files` + `@` popover), E3-X1 scoped MCP token, E7 P7-U3, E6-U4 origin cards, E2+E7 milestone review + fixes
(`bc5b601`, `163a69b`), contrast tokens, releases 1.2.0 (10) and 1.3.0 (11), daemon redeploy to 1.2.0.
Mailbox: my 2026-12-22 entries were mis-numbered #44–#46 and are renumbered #64–#66.

## Rules from the user

- **Executor model chain:** `antigravity/gemini-4-hydrogen-medium` → Codex if no quota → Anthropic Sonnet. Never block on it.
- Coding goes to mahcode executor sessions (`ttl_seconds: 3600`, `parent_session_id` = your mahcode session); the manager
  reviews diffs, runs gates, commits, pushes. Always `wait_for_session`.
- **Daemon restart only in an idle window** — never interrupt `dt` runs (user: "подождать пока dt закончит").
- CLI alias `mac` (never `mc`). No Rust CORS edits. Secrets only in 0600 files, never printed (API token copy:
  `tr -d '\n' < ~/.config/mahcode/secrets/api-token | pbcopy`).
- Talk to the user in Russian, terse; they call the agent Алёна (feminine forms); times in Helsinki EET.
- `cargo` is not on PATH in plain shells: `export PATH="$HOME/.rustup/toolchains/stable-aarch64-apple-darwin/bin:$PATH"`.
- Commit footer: `Co-Authored-By: <model> <noreply@anthropic.com>`.
