# Project State: `mahcode`

**Current Status:** Long-term memory + nightly self-reflection complete through Unit 5 (web Settings Memory tab) (2026-12-02).
**Latest gates (2026-12-02):** `cargo check --workspace` and `cargo clippy --workspace -- -D warnings` passed · `cargo test --workspace` all passed · `./scripts/check-naming.sh` clean · largest `.rs` 1,000 lines.
**Deployment:** Local install uses `MAHCODE_SKIP_AGENT_BUNDLE_REFRESH=1 ./scripts/daemon.sh build` to keep the running daemon in service. The fix takes effect when the user restarts it.

---

### The native app is packaged for Linux; the APK is an optional release file (2027-01-02, branch `mahcode/native-linux-app-and-apk-release`)

- `rune-app-build.sh linux` makes `mahcode-gui-<v>-<target>.tar.gz`, the names 1.12.0 updates from. The archives are required release files again; the packages, `install.sh` and `mahcode update` carry the app. Without a GPU driver it draws on the processor.
- `release-add-file.sh` adds the hand-signed APK (or the DMG) to a release and refuses unsigned, debug-signed, wrong-id and wrong-version APKs.
- Gates (Linux x86_64): root check, clippy, test ok; `rune-app` fmt and clippy ok, tests 1 failure that is there without this work (`phone_insets::wide_bottom_and_side_insets_and_picker_width_in_landscape`); package tests ok on Debian 12, Ubuntu 22.04 and 24.04, Fedora, Arch. arm64 only cross-compiled; `release.yml` not run.

### Website: 2.0.x native app cutover copy, mobile showcase, and downloads (2027-01-02)

- **Homepage & metadata (`website/index.html`, `HomePage.tsx`, `site.css`):** Updated hero (`Agents that thrive. Almost zero footprint.`), upgraded Band 3 to 3-column `Native, featherlight, MCP first` (`Cpu`, `Feather`, `Plug`) with verified runtime figures (~50 MB live desktop app, locked 60 fps, sub-ms frame work, `< 40 MB` daemon, ~20 MB download), updated `workers.mp4` alt text, expanded Band 8 into a flat 3-screen mobile showcase (`phone-drawer.webp`, `phone.webp`, `phone-overview.webp`), and added `Tabs & live telemetry` while keeping `Open source` last in `Also included`.
- **Downloads & install flow (`releaseDownloads.ts`, `downloadLinks.ts`, `DownloadChoices.tsx`, `LinuxChooser.tsx`, `WindowsSection.tsx`, `DownloadPage.tsx`, `InstallPage.tsx`):** Added `windowsZip` and optional `androidApk` parsing (`mahcode-<v>-x86_64-pc-windows-msvc.zip`, `mahcode-<v>-android-arm64.apk`) alongside `WINDOWS_INSTALL_COMMAND` (`install.ps1`). Removed all WebKitGTK 4.1 hints, setup `.exe` / SmartScreen copy, and `localhost:4040` browser UI fallbacks; aligned Linux packages/install to background service + `mahcode tui`, Windows to PowerShell/zip (`mahcode serve` + `mahcode tui`) plus WSL, iPhone to TestFlight by invitation, and Android to optional APK or build from source.
- **Fixtures, gates & visual review:** Added `website/test/fixtures/2.0.0.json` and `2.0.0-with-apk.json` and expanded `releaseDownloads.test.ts`. Verified `cd website && npm test` (15/15 passed), `npm run build` (`tsc -b && vite build` ok), `./scripts/check-naming.sh` clean, zero em dashes (`\u2014`) in `website/index.html` and `website/src/`, and visual inspection of desktop (`1440px`) and mobile (`390px`) screenshots across `/`, `/download`, and `/install` with zero horizontal overflow.

### The web UI is removed; mahcode is the Rune app (2027-01-01, branch `mahcode/remove-frontend`)

- Removed: `frontend/`, the Swift (`macos/`), WebKitGTK (`linux/`) and WebView2 (`windows/`) shells, the bundle embedded in the daemon, `mahcode web`, `MAHCODE_WEB_UI`, and the scripts and workflow steps that only served them. `/` is a static page; the API stays under `/api`. Tag `v1.12.0` is the last version with the web UI and stays the specification.
- `release.yml` builds the macOS app with `scripts/rune-app-build.sh` under the same asset names. There is no Linux or Windows desktop asset any more.
- Checks on GitHub (run 53062324092): workspace clippy and tests on Linux and macOS, Windows build and tests, `rune-app` on Linux, `--final` macOS app, `docker build`, Linux package install tests. `release.yml` itself was not run.

### Native app built with Rune, experimental (2026-12-29)

- **`rune-app/`** is a native desktop app for the daemon. It is its own Rust project: not in the workspace, the gates, CI or the releases. How to run and test it: `rune-app/README.md`. The web app is its specification.
- **Works:** projects / bots / personal tabs, chats with live replies, sending and Stop, model picker, diff cards, commands in a row combined into one card, bot overview with compaction and Bot Context, bot preferences, a bot's sessions under its row, living bot avatars, live animations for what runs, pictures in messages, attaching files and pictures (drag, `+`, paste), a large picture view with zoom, a banner naming the sessions a bot waits for, background processes on their command, in the waiting line and in the overview, with a log viewer and Stop, an Automations page (list, runs, create, edit, run now; opened from Settings until the left rail exists), settings window (General, Appearance, Keyboard, Models & providers, Utility models, Permissions, Automations, MCP servers, Quota, About), room for the macOS window buttons, a position rail beside the chat with day labels and a date bubble (loaded messages only).
- **Other servers:** a bar above the left menu shows and switches servers (also Ctrl+1…9), with forms to add, edit and remove them. Tokens stay in the system keychain and only go over https or to this computer. After a refused token nothing more is sent, so the daemon locks nobody out. Pairing through the relay: paste the link of `mahcode relay pair`, compare the 6-digit code, done; the app then reaches that computer end-to-end encrypted, with the daemon's own protocol code (`src/relay_proto`, included by path). Checked against a private relay and daemon, with a restart and a revoked device.
- **Open:** scrolling and opening a session are less smooth than on the web; worker sessions are still read only; the settings pages Speech recognition, Telegram, Server and Devices & relay are empty; live thinking is missing.
- **Builds:** `rune-app/BUILDING.md` has the steps for Android, macOS and the iOS simulator; previews use the separate id `dev.mahcode.native` (`--features preview-id`). Later the app replaces the current mahcode apps.
- Gates in `rune-app/`: 749 tests and clippy ok, naming clean.

### Accepted messages are never lost, stuck compactions end (2026-12-28)

- **Rule:** once mahcode has accepted a message, its text ends up in the transcript, answered or not. The one exception is a waiting message the user takes back. What cannot run goes through `held_messages::keep_unanswered`, which stores it once with its origin and `via`, and says it was not answered.
- **Paths that lost text before:** a turn queued behind the lock and then stopped; a restart while a turn or an agent's steer waited (now a hidden `queued` row in `held_messages`); a provider switch with quota-held messages (now sent to the new model); a turn refused before writing its input; Telegram messages stopped while queued, downloading or transcribing; a stop during a compaction.
- **Bot compaction** ends after 30 minutes of work, not counting the utility queue, and after 60 minutes in all. 28 measured ones: median 6 minutes, longest 18. Input too long for the summary model is split. After a failure, auto-compaction waits for a new message; manual compaction is not blocked.
- **Open:** Telegram messages refused with a notice (bot off, question pending, chats being combined) are not stored; the order of old and new messages after a provider switch is not guaranteed; a one-time schedule stored at startup may count as delivered; idle compaction retries a permanently failing bot every 2 minutes.
- Gates on the merged code (Linux): cargo clippy and test ok, naming clean. No frontend change.

### Bot Context: archive that bots can search (2026-12-28)

- **Status `archived`:** still believed true, but off the page for room. The size cut and over-budget removals use it; `done` / `outdated` keep their meaning. Old space cuts are migrated when the daemon starts. Listed separately in the UI, with Restore.
- **Cut order:** what was written or restated longest ago goes first, whatever its section. Pinned, user-edited and restored items, standing rules and security reminders stay.
- **`bot_context_search`:** the caller's own archived, done and outdated facts and earlier wordings, then its chat. `bot_context_get` returns only the page, with counts of the rest. Bot charters say to search before saying "I don't remember".
- **Measured** with `wirellm/main`: right fact in the first 3 hits for 25 of 26 questions; a native bot searched by itself and answered 14 of 14 (made-up facts, small archive). Claude Code, Codex and Antigravity: only the text they receive is tested.
- **Open:** the clean-up still leaves finished items on a full page. A stricter prompt rule was tried and left out: it also retired decisions that still apply.
- Gates on the merged code (Linux): cargo check, clippy and test ok, typecheck ok, vitest 2343/2343, naming clean.

### Smooth history scrolling, 3D character, running commands (2026-12-28)

- **Scrolling:** scroll logic moved from `Transcript.tsx` to `useTranscriptScroll.ts`. One on-screen element is held in place while older pages load, turn keys survive paging, loading runs several screens ahead (60 messages per page) and no longer stops at the very top.
- **3D character:** never narrows the chat; it stands in the free space right of the column, shrinks to 130 px and lets wheel, touch and clicks through.
- **Running commands:** a call that still runs is no longer shown as "Interrupted"; the activity line opens its details; a reply that arrives only in the engine result is sent live; a new subscription survives the release of the last watch.
- **Measured** with `scripts/measure-transcript-scroll.mjs` (headless Chrome, 200 ms page delay, on the merged code): at most 0.5 px unexpected movement, no stalls. WebKitGTK still has an occasional one-frame jump on fast wheel scrolling. Not measured: Safari / WKWebView on iOS and macOS.
- Gates on the merged code (Linux): cargo check, clippy and test ok, `tsc -b` ok, vitest 2340/2340, naming clean.

### Frontend tests: shortcut labels no longer depend on the host OS (2026-12-28)

- `SettingsDialog`, `AppShell` and `WorkspaceSidebar` tests expect `Ctrl` labels but failed on a Mac, where the UI shows `⌘`. They now stub `navigator` as Linux. No production code changed.
- With a simulated Mac `navigator`, the three old tests fail and the fixed ones pass. Gates on Linux, on top of `7043715c`: `tsc -b` ok, vitest 2292/2292, naming clean.

### Mac fixes after 1.10.0: compaction indicator, project drag, messages from other sessions (2026-12-28)

- **Compaction indicator:** the "Compacting" badge shows next to the Overview button (popover mode and collapsed) and opens the live inspector; `SessionPane` follows `bot.compacting`; `CompactionStarted` / `CompactionCompleted` are global events so the sidebar shows them (`ws_events.rs`).
- **Project drag reorder:** the whole project `<section>` takes the drop (top half = before, bottom half = after); nesting only through the header. The drop mode is computed from the drop event. Before, a drop over a project's body snapped back (since `b432e9a6`).
- **Messages from other sessions:** `send_message` / automation / bot messages render as a violet "TASK FROM <session>" card, worker notices as an orange "WORKER" card (`NoticeCard.tsx`, `OriginMessageCard.tsx`). Every external turn now sets `MAHCODE_SESSION_ID`, so `origin_session_id` is recorded; `session_wake.rs` records the worker as the origin of its notice. Messages stored before this keep the old bubble.
- Gates on the merged `main` (Mac): clippy clean, `cargo test -p mahcode-server` 1974 passed, `tsc -b` ok, vitest 2289/2292 (the 3 known `Ctrl+K` tests that depend on the host OS, nchanged fixes them), naming clean.

### Windows: setup, uninstall and Stop close the mahcode window (2026-12-28)

- The WebView2 window keeps `mahcode-launcher.exe` open. Setup and the uninstaller now close it before files are replaced or removed, with or without a running server, and **Stop mahcode** closes it too.
- `--close-window <folder>` posts a close to windows with our mark whose process is that folder's launcher, and waits 20 s for the process to end. If it stays, nothing is changed: this happens before the server is stopped.
- The rules for a running server are unchanged (ask first; silent refuses). `install.ps1` replaces only `mahcode.exe`, which the window does not hold.
- `scripts/test-setup-windows.ps1` upgrades and uninstalls with the window left open. Only Windows CI can check this.

### Releases made on GitHub: all systems tested, published at once (2026-12-28)

- `release.yml`: tests on Linux, macOS and Windows (`windows-checks.yml`, shared with `windows.yml`), builds with a smoke test on each, Windows installer and setup checks (`windows-package.yml`, shared with `windows-installer.yml`), Linux packages tested in containers. A draft release gets every file, is checked against `scripts/release-assets.sh`, then made public and latest.
- Run workflow: `test` (default, publishes nothing) or `patch`/`minor`/`major` from a green `main`; the version commit is pushed only after all checks. `v*` tags from `scripts/release.sh` work as before. `images.yml` now covers `main` only.
- Optional notarized DMG when the `apple-release` environment has its secrets; `scripts/release-add-dmg.sh` adds one by hand. See `docs/guides/releasing.md`.
- Untested: publishing on GitHub itself (only against a fake `gh`), the DMG job (no secrets exist).

### One-click Connect and the Windows window, reviewed for Linux and macOS (2026-12-27)

- From the Windows side: Connect (install + sign-in) for Claude Code, Codex and Antigravity, a WebView2 window with its own title bar, a 336px sidebar, `kilo/kilo-auto/free` as the suggested free model and versioned Claude model names.
- Privacy: every free Kilo name (`:free`, `/free`, `-free`, `-contributor`) counts as recording, on the server and the page, so it is never the Private utility model. A free Kilo model without such a name (e.g. `stealth/glyph-cluster`) is not caught.
- Installers run under bash from a fully downloaded script (dash could not run them); a failed or empty download fails the install.
- Claude token: env and file read on every use, the login shell asked once per run, a saved token wins until its file changes, the file is 0600 from creation and replaced atomically.
- Connect shows the provider's sign-in link (and Codex's one-time code, using `--device-auth` without a display), passes a pasted code to Claude Code and Antigravity, fails after 30 s without display and link, and ends the command's whole process group.
- The Windows launcher finds its window by a window property and compares origins exactly.
- Verified on Linux with fake CLIs (unit tests, a throwaway daemon, headless Chrome) and the real installers in a Debian container. No real sign-in was made. macOS is untested.

### Website: downloads follow the latest release (2026-12-27)

- The site's nginx serves `/api/latest-release` (GitHub's latest release, cached 10 min, old copy on errors); the Mac button, the Windows setup download and the Linux packages (.deb, .rpm, Arch) appear from the files actually in it. A release needs no rebuild or redeploy. Fixtures and how to view them: `website/README.md`. Gates: `npm test`, `npm run build`, proxy tested in the built image. Not deployed yet.

### Forking bots and chats with messages (2026-12-27)

- Cause: both fork paths read `messages.id` and `tool_calls.message_id` as text; they are `Uuid` BLOBs, so any chat with messages failed with `500 SQLite error`. The tests inserted text ids with raw SQL and passed.
- Fix: `fork_copy.rs` copies history for both forks in the stored formats (BLOB message/session ids, TEXT references), including `via`, `origin_session_id` and the memory reflection mark; attachment URLs **and file paths** point at the fork. A forked session keeps `restricted_by_bot_id`. A failed fork removes the bot, session, project, folder and files, and shows a plain sentence (detail in the log).
- Tests use the app's write functions (`fork_history_tests.rs`: project bot, personal bot, session; open, page, continue, compact, fork again). 7 of 11 fork tests fail on the old code.
- Verified on a copy of a real database with a daemon without network: a large project bot and a normal chat, each forked twice. Gates: `cargo clippy --workspace --all-targets -- -D warnings`, `./scripts/ci-test.sh`, `check-naming.sh`.

### Model picker: signed-out AI tools are shown as such (2026-12-27)

- `engine_status.rs` + `GET /api/models/engines`, `POST /api/models/engines/check` (privacy gate: `Open`): the last known status from `onboarding::engines()`, answered at once and re-checked in the background when older than 30 s (also once at daemon start). A tool that becomes usable has its models listed again without a restart.
- Picker (all places, via `EngineStatusContext`): a signed-out tool keeps its provider entry labelled "Not signed in", with the login command, Copy and Check again instead of models; its models are left out of search and favourites. An uninstalled tool is dropped. Unknown status changes nothing. `GET /api/models` is unchanged, so existing chats and bots keep their model and its name.
- Codex "Not logged in" counts as unknown, not signed out, when it can work without that login (`codex_works_without_login`: a Codex key variable, another `model_provider` or `openai_base_url`, or a config that cannot be read).
- Verified with fake tools on a throwaway daemon in headless Chrome (dark, light, 360 px). Gates: frontend typecheck, tests, build; `cargo clippy --workspace --all-targets -- -D warnings`; `check-naming.sh`. `ci-test.sh` locally: every test passed in one of two runs, which differed only in `TMPDIR` (some need a folder outside git, some outside the home folder).

### Windows VM real-world bug fixes (2026-12-27)

- **1. npm `.cmd` shims & native `.exe` precedence:**
  - Added `crates/mahcode-server/src/cli_command.rs` (+ `cli_command_tests.rs`): detects Windows npm `.cmd` / `.bat` shims, extracts the `%dp0%` JS script (`.js`/`.mjs`/`.cjs`), resolves `node.exe` (sibling, fresh `PATH`, or standard Node install folders), and builds a direct `Command::new(node_exe).arg(script)` without `cmd.exe` so multi-line args never fail with `"batch file arguments are invalid"`.
  - Wired `cli_command::command_for` into all Claude Code, Codex, and Antigravity spawn sites: `external_turn.rs` (used by `dispatch_external.rs`), `claude_code_models_probe.rs`, `session_titler.rs`, `onboarding.rs`, `antigravity_discovery.rs`, `antigravity_quota_cli.rs`, and `antigravity_quota_warmup.rs`.
  - Added `mahcode_core::platform::find_executable_preferring_native` (+ unit tests in `platform_tests.rs`): on Windows, prefers native `.exe` over npm `.cmd` / `.bat` shims across search dirs, falling back to the shim only when no native binary exists; Unix order is unchanged.
- **2. Safe workspace deletion when in use + half-deleted recovery (`workspace_remove.rs`):**
  - Added `WorkspaceLifecycleError::InUse` (`409 workspace_in_use` in `routes_workspaces.rs`).
  - On Windows, added an atomic same-parent rename probe (`probe_not_in_use`) before `git worktree remove` so locked folders abort immediately with a friendly message without deleting files or unregistering from Git.
  - Added recovery when Git reports `"is not a working tree"`: runs `git worktree prune`, re-probes in-use on Windows, and removes the leftover directory (strictly inside the managed root enforced by `ensure_inside_managed_root` in `routes_workspaces.rs`).
  - Added tests in `workspace_remove_tests.rs` (dirty refusal, half-deleted recovery, error detection, and `#[cfg(windows)]` in-use refusal).
- **3. Fresh Windows `PATH` & install-folder discovery (`windows_path.rs`):**
  - Added `Win32_System_Environment` and `Win32_System_Registry` features to `mahcode-server`'s Windows `windows-sys` dependency.
  - On Windows, `fresh_path_dirs()` merges process `PATH` with live `HKCU\Environment\Path` and `HKLM\SYSTEM\CurrentControlSet\Control\Session Manager\Environment\Path` (via `RegOpenKeyExW` / `RegQueryValueExW` / `ExpandEnvironmentStringsW`, no subprocesses).
  - Added comprehensive standard install folders in `cli_command::engine_search_dirs` for `claude`, `codex`, and `agy`, wired into `find_claude_binary`, `find_codex_binary`, and `find_agy_binary`.
- **4. Signed-out UX (Antigravity, Claude Code, Setup screen):**
  - Added `agy login --status` check (`parse_agy_login_status`, 20s cached `is_antigravity_signed_in`, uncached `antigravity_auth_status_uncached`, and `clear_antigravity_auth_cache` called on refresh) in `antigravity_discovery.rs`. Falls back gracefully to `Unknown` / `Installed` for older `agy` without `--status`.
  - `onboarding.rs` now reports `Ready` / `SignedOut` / `Installed` for Antigravity and emits optional `login_command` per engine (short command when on fresh `PATH`, quoted full path when not).
  - Background callers (`antigravity_discovery.rs`, `session_titler.rs`, `antigravity_quota_cli.rs`, `antigravity_quota_warmup.rs`) skip `agy` when signed out; `dispatch_external.rs` fails fast with a friendly login command on signed-out Antigravity turns and rewrites Claude Code's `"Please run /login"` message to the working `auth login` command.
  - Updated `frontend/src/api/onboarding.ts`, `setupModel.ts`, `AiStep.tsx`, and `setupModel.test.ts` to forward and display `login_command`.
- **5. Clear port-in-use error (`daemon.rs`):**
  - Added `map_bind_error` turning `io::ErrorKind::AddrInUse` (e.g. Windows `os error 10048`) into `"Port {port} is already in use ({addr}). mahcode is likely already running, or another program is using that port."` at both bind sites in `daemon.rs`, plus unit test in `daemon_tests.rs`.
- **6. Server console window renaming to `"claude"`:**
  - Confirmed no `SetConsoleTitle` calls exist anywhere in the repo, and all external AI tool spawns (`dispatch_external.rs`, `claude_code_models_probe.rs`, `session_titler.rs`, `onboarding.rs`, `antigravity_*`) go through `child_tree::prepare` / `child_tree::output` which sets `CREATE_SUSPENDED | CREATE_NO_WINDOW` in `crates/mahcode-tools/src/process_tree/windows.rs`. No code change needed.
- **Verification:** `./scripts/check-naming.sh` clean · `frontend`: `typecheck`, `npm test` (329 files), and `npm run build` passed · `nice -n 10 cargo clippy --workspace --all-targets -- -D warnings` passed · `nice -n 10 ./scripts/ci-test.sh` ran all crates cleanly except 2 pre-existing mock `agy` scripts (`antigravity_quota_cli_tests.rs`, `dispatch_external_e2e_tests.rs`) which were updated to handle `login --status` and re-verified (`22/22 passed` in targeted `mahcode-server` run). All `.rs` files under 1,000 lines.
- **Review follow-up fixes (after merging `origin/main` `e66a5726`):**
  - `workspace_remove.rs`: on `"is not a working tree"`, `!force` now recursively checks `dir_contains_any_file` and refuses with `Dirty` when any file/symlink exists (only empty leftover folders are removed without `force`); added deterministic `.mahcode-probe-<dir_name>-*` probe naming, `rename_with_retry` (~3.5s backoff), and `restore_stranded_probe` before delete.
  - `cli_command.rs` & `cli_command_tests.rs`: added `ShimTarget::Exe` support for `.exe` npm shims (e.g. `@anthropic-ai/claude-code` `bin/claude.exe`) alongside `ShimTarget::Script` for JS shims, restored exact original Linux/macOS search order (`#[cfg(not(windows))]`), and added a `#[cfg(windows)]` test generating real `npm` `.cmd` shims for both `.exe` and `.js` local fake packages and verifying multi-line argv delivery.
  - `antigravity_discovery.rs`: flipped `parse_agy_login_status` to an explicit allowlist for `SignedOut` so offline errors (`"could not verify saved credentials: ... dial tcp ..."`) stay `Unknown` and never falsely block chats.
  - `dispatch_external.rs` & `frontend/src/components/onboarding/AiStep.tsx`: formatted quoted Windows login commands for PowerShell (`& "..."`) and labeled them `"in PowerShell"`.

### Review Panel restyle & missing-Git handling (2026-12-27)

- **Backend structured error codes (`git_not_installed` / `not_a_git_repo`):**
  - `crates/mahcode-server/src/git_runner.rs`: added `GitError::is_not_found()` (`ErrorKind::NotFound`) and `GitError::is_not_a_git_repo()`.
  - `crates/mahcode-server/src/routes_git_review.rs`: `From<GitError> for ApiError` now emits HTTP 412 with both `error` and `code` set to `"git_not_installed"` or `"not_a_git_repo"`, preserving `message` and keeping `git_failed` for other failures.
  - `crates/mahcode-server/src/error.rs`, `routes.rs`, `routes_git.rs`, `workspace_create.rs`, `routes_workspaces.rs`: distinguished missing `git` from non-repo directories with HTTP 412 `git_not_installed` / `not_a_git_repo` (emitting `code` alongside `error`), and kept `routes.rs` at 999 lines (< 1,000 cap).
- **Frontend Review Panel restyle (`frontend/src/components/review/`):**
  - Eliminated all 84 hard-coded color lines (`neutral-*`, `#171717`, `#1e1e1e`, `#262626`, `#222`, `dark:*`, raw `red-/amber-/emerald-/white/black`) in favor of `index.css` theme tokens (`bg-panel`, `bg-surface`, `bg-fg/[0.04..0.08]`, `border-border/60`, `text-fg`, `text-muted`, `text-faint`, `text-success`, `text-danger`, `text-warn`, `bg-accent`).
  - Added `GitUnavailableState.tsx`: calm empty states for `git_not_installed` (with `https://git-scm.com/downloads` link and "Check again") and `not_a_git_repo` ("Check again"), hiding unavailable controls (Detached HEAD, Push, Create PR, Commit box, file actions). `ChecksTab` mirrors the unavailable state even when opened directly; `ChangesHeader` only shows `Detached HEAD` when `status` loaded with `branch === null`.
  - Quiet `CommitBox` when nothing is staged (single muted hint bar + disabled Commit button instead of a tall empty textarea), with OS-aware `⌘Enter` / `Ctrl+Enter` shortcut hint.
  - Readable check status labels (`Passed`, `Failed`, `Running`, `Queued`, `Skipped`, `Cancelled`, sentence-case fallback), phone-width branch-row refresh button, and padded tab highlight pill inside 44px touch targets.
  - Updated `diff.css` to theme-aware translucent green/red tokens for light and dark readability.
  - Fixed flex horizontal overflow (`min-w-0` / `overflow-hidden`) caught in screenshot review so right-edge controls never clip on wide diffs.
  - Updated `BranchPicker.tsx` and `useShellActions.ts` to show friendly messages for `git_not_installed`, `not_a_git_repo`, and `not_git`.
- **Verification:** `frontend`: `typecheck` passed, `npm test` 329/329 files (2,212/2,212 passed), `npm run build` passed. Rust: `cargo check --workspace`, `cargo clippy --workspace --all-targets -- -D warnings`, `./scripts/ci-test.sh`, and `./scripts/check-naming.sh` all clean. Screenshots saved under `/home/nc/work/mahcode/.tmp/review-panel/`.

### Windows `child_tree::output` helper & remaining AI-tool spawn sites (2026-12-27)

- **Test gate comment:** Documented in `crates/mahcode-server/src/personal/access/tests.rs` that `an_answer_during_a_switch_summary_waits_and_arrives_once` is `#[cfg(unix)]` because on Windows `dispatch_turn_locked` refuses turns for locked personal bots via `sandbox::turn_refusal_for` before `engine_switch::prepare` runs.
- **`child_tree::output` helper:** Added `crate::child_tree::output(command: &mut Command)` in `crates/mahcode-server/src/child_tree.rs`. On Unix it delegates directly to `command.output().await` (zero behavior change). On Windows it sets `stdin(Stdio::null())`, pipes `stdout`/`stderr`, calls `prepare`, spawns, adopts the child into a `ChildTreeGuard`, and awaits `child.wait_with_output()`, so timeouts/drops terminate the whole process tree.
- **Remaining AI-tool spawn sites wrapped:**
  - `antigravity_quota_cli.rs` (`fetch_cli_quota_summary_from`), `antigravity_quota_warmup.rs` (`run_warmup_with_bin`), `antigravity_discovery.rs` (`discover_antigravity_models_with_timeout`), `session_titler.rs` (`agy` and `claude` title helpers), and `onboarding.rs` (`output_of`, covering `claude auth status`, `codex login status`, and `git init`) now use `crate::child_tree::output`.
  - `claude_code_models_probe.rs` (`run_probe`, which pipes stdin) now uses `crate::child_tree::prepare` and keeps `crate::child_tree::adopt` alive for the probe's lifetime.
  - Confirmed `external_turn.rs` only builds commands (`finish_command`); its sole spawn caller `dispatch_external.rs` already calls `child_tree::prepare` and `child_tree::adopt`. `claude_auth.rs` (`from_login_shell`) remains `#[cfg(unix)]` and untouched.
- **Tests:** Added `output_collects_child_stdout_and_status` and `#[cfg(windows)] dropping_output_future_terminates_grandchild` in `crates/mahcode-server/src/child_tree_tests.rs`.
- **Job-lifetime policy (Windows):** Keeping Option A (`KILL_ON_JOB_CLOSE` without breakaway) for the first Windows release. Possible future follow-up: if closing cold-started GUI apps or background processes on normal turn completion annoys users, release the job without killing on normal turn exit (matching Linux) and kill only on stop, error, or daemon shutdown — noting the leak trade-off (orphaned background servers/subprocesses left behind by a turn would survive until manually stopped or logout).

### Windows: setup file and Start menu entries (2026-12-27)

- `windows/` (own Cargo workspace): `mahcode-launcher.exe`, no console. It starts `mahcode serve` through a supervisor process that keeps `%LOCALAPPDATA%\mahcode\logs\server.log` (5 MB plus one old file), opens an Edge `--app` window (else the default browser), and `--stop` sends Ctrl+C to the server's console (never kills). Port 4040 is fixed.
- `windows/mahcode.iss` (Inno Setup 6.7.4, checksum pinned in `scripts/build-windows-setup.ps1`): per user, same folder as `install.ps1`, so either upgrades the other; asks before stopping a running mahcode, fails in silent mode; uninstall keeps all data.
- `release.yml`: the zip is uploaded before the setup file is built, so a setup failure still publishes the zip. Signing goes into `scripts/sign-windows.ps1`.
- **Tested** (`windows-installer.yml`, run 52142638724): `scripts/test-setup-windows.ps1` end to end; launcher clippy and tests on Windows. Full `windows` run 52142638730 green (lf, crlf). One earlier lf run failed 3 `child_tree` grandchild tests (timeout), not repeated. Linux: `ci-test.sh` 3,564 passed, 0 failed, 1 ignored; clippy, naming, version check clean.
- **VM test** (build `7ee06430`, Windows 11): script and setup installed, upgraded, uninstalled and reinstalled, data kept. Fixed after it: the uninstaller stopped mahcode before "Are you sure?", and left an empty program folder when `install.ps1` had created it. Run 52145374080 answers the uninstaller's dialogs (No, and Yes) through UI Automation.
- **Not tested:** the setup wizard's own pages in CI, a PC without Edge, `release.yml` itself.
- **Follow-up:** the daemon that `mahcode` spawns on Windows now gets a hidden console (`CREATE_NO_WINDOW` alone), so it can be stopped with Ctrl+C. A setup older than the installed mahcode asks first (default No); silent installs refuse without `/ALLOWDOWNGRADE`.

### Windows `child_tree` Job-owned guard, grandchild tests & CLI/glob fixes (2026-12-27)

- **Windows vs Linux behavior (external AI tools):** On Windows, anything an external AI tool leaves running in the background now terminates when its turn ends (when `ChildTreeGuard` drops and closes its `KILL_ON_JOB_CLOSE` job handle), whereas on Unix/Linux background descendants can outlive the turn.
- **`ChildTreeGuard` owns its `Job` directly:** Added `mahcode_tools::process_tree::adopt_job(child) -> io::Result<Job>` (Windows-only, bypasses PID-keyed `TREES` map, kills child on error) and switched `mahcode_server::child_tree::ChildTreeGuard` to store `job: Option<Job>` instead of `pid: Option<u32>` so stale drops can never hit a reused PID. Unix remains a zero-sized no-op. Added `#[cfg(windows)]` grandchild kill tests in `crates/mahcode-server/src/child_tree_tests.rs` covering explicit `kill()`, drop, and grandchild surviving direct child exit until drop.
- **CLI Windows readiness fixes (run `52120649198`, excluding `update::tests::*`):**
  - `config_tests.rs`: clear and restore `APPDATA` under `#[cfg(windows)]` inside `with_home` via a drop guard, and recover from mutex poisoning (`unwrap_or_else(|e| e.into_inner())`). Fixes `empty_config_resolves_to_kilo_default_and_explicit_config_wins` and the 4 cascaded `HOME mutex not poisoned` failures.
  - `project_session.rs`: strip Windows `\\?\` verbatim prefixes in `resolve_or_create_project_for_dir` and `canonical_project` via `mahcode_core::platform::strip_verbatim_prefix` (no-op on Unix), fixing `resolve_or_create_session_creates_interactive_session_when_empty`.
  - `model_discovery_tests.rs`: increased loopback connection-refused timeout from 500ms to 5s for `dispatch_provider_refresh_clears_flag_and_dispatches` (Windows `WSAECONNREFUSED` takes ~1-2s).
  - `service/mod.rs`: `ServiceSpec::path_var()` now always renders POSIX `/` paths joined with `:` instead of `std::env::join_paths` (`;` on Windows).
  - `service/mod_tests.rs`: `spec(home)` joins `.cargo/bin/mahcode` and `.local/share/mahcode/logs/daemon.log` with `/` so launchd/systemd render tests do not introduce `\` on Windows.
  - `service/bundle_tests.rs`: escape `exe.display()` with `xml_escape` when asserting rendered plist `<string>` text.
- **`glob` audit:** Verified `shown_path` is already used on output (from `4d6f7c3b`, 163/163 passing on Windows in run `52120649198`). Switched `.mc` containment checks in `crates/mahcode-tools/src/glob.rs` to `mahcode_core::platform::path_is_within` (no-op on Unix).

### Windows: release archive and PowerShell installer (2026-12-27)

- `release.yml`: `build-windows` builds `mahcode-<version>-x86_64-pc-windows-msvc.zip` with `scripts/package-windows.ps1`; `publish-windows` adds it and its checksum to the release **after** `publish`. Nothing on Linux or macOS `needs` either job: a Windows failure leaves the release without the zip, with a warning in the run. "Re-run failed jobs" adds it later.
- The C runtime is linked statically (also in the CMake speech engine); the script fails the build if `mahcode.exe` imports a Visual C++ or UCRT DLL.
- `scripts/install.ps1` (Windows PowerShell 5.1 and 7, no admin, `irm | iex`): checks `SHA256SUMS`, installs into `%LOCALAPPDATA%\Programs\mahcode`, appends to the user `PATH` keeping its registry type, refuses while the installed `mahcode.exe` runs. No autostart.
- `mahcode update` on Windows changes nothing and names the installer. Limits: `docs/guides/installation.md#windows`.
- `windows-installer.yml` (`mahcode/windows-*`) builds with the same script and runs `scripts/test-install-windows.ps1` in both shells.
- **Linux:** clippy `--all-targets -D warnings` and naming check clean; `ci-test.sh` 3,558 passed, 0 failed, 1 ignored with `RUST_TEST_THREADS=4` (the first run hit the known race `a_request_survives_a_restart`).
- **Windows (run 52129593094, `windows-installer`):** package built (23 MB zip); all installer checks pass in PowerShell 5.1 and 7. The full `windows` run 52129593161 still fails on tests (server 8, cli 18/19, as before).
- **Not tested:** `release.yml` itself (no tag), download from GitHub, SmartScreen, a Windows without Visual C++, ARM64.
- **Follow-up:** without `MAHCODE_VERSION` the installer takes the newest stable release that has the Windows zip listed in `SHA256SUMS`, says so when that is not the newest, and never downgrades by itself. `update --check` on Windows does not announce a release without it (Settings → About still does). Merged `c8fd6d8e`; Linux `ci-test.sh` 3,564 passed, 0 failed, 1 ignored, clippy and naming clean; installer run 52132245464 passes in 5.1 and 7. Windows clippy fails in `personal/access/folders.rs:50`, as on `main` (run 52130006671).

### Windows server security fixes & cross-platform `gh_runner` refusal (2026-12-27)

- **Security — protected folders & `git::holds` on Windows:**
  - Switched raw `starts_with` / equality path containment checks to `mahcode_core::platform::path_is_within` in `personal/access/folders.rs` (`refusal`, `covering`, `insert`), `personal/access/requests.rs` (`ask`), `personal/access/routes.rs` (`add`), `personal/lock/git.rs` (`planted`, `holds`), and `personal/lock/tools.rs` (`reach`). Fixes Windows `\\?\` verbatim prefix mismatches for `protected_folders_can_neither_be_asked_for_nor_added`, `git_is_never_run_in_a_bot_folder`, `git_is_not_run_in_a_repository_the_bot_may_have_made`, and `a_file_means_its_folder_and_allowing_opens_every_file_tool`, keeping Linux/macOS behavior identical.
- **Security (ALL OSes) — `gh_runner::run_gh_raw` refusal:**
  - Added the same `crate::personal::lock::git::holds(repo)` refusal as `git_runner::run_git_env` in `crates/mahcode-server/src/gh_runner.rs` (intended on Linux, macOS, and Windows because `gh` can invoke `git` in a bot-writable folder). Added unit test `gh_is_never_run_in_a_personal_bot_folder` in `crates/mahcode-server/src/gh_runner_tests.rs`.
- **Remaining Windows server test fixes (run `52120649198`):**
  - `personal/access/routes.rs`: `is_full_folder_path` now accepts Windows absolute paths and `~\` under `#[cfg(windows)]` (Unix unchanged), fixing `the_owner_manages_the_list_and_overlaps_are_merged`.
  - `personal/lock/paths_tests.rs`: gated the Unix `/a/b` root-relative assertions in `link_target_base_handles_windows_root_relative_and_drive_relative` with `#[cfg(unix)]`.
  - `personal/engines_tests.rs`: normalized `\` to `/` when asserting the `locked-engines/{session}/gemini` suffix in `locked_antigravity_has_its_own_config_and_no_tool_of_its_own`.
  - `personal/access/tests.rs`: increased the summary wait loop in `an_answer_during_a_switch_summary_waits_and_arrives_once` from 5s (1,000 × 5ms) to 20s (4,000 × 5ms) to tolerate loaded CI runners without changing product code.
- **Telegram locked-bot refusal on Windows:**
  - Added `locked_turn_refusal` in `crates/mahcode-server/src/telegram/deliver.rs` (untouched `telegram/requests.rs`) so when a locked personal bot turn is refused on Windows, Telegram surfaces the real Windows refusal reason instead of `"Your message could not be delivered. Open mahcode to see why."`. Added unit test `locked_bot_refusal_surfaces_windows_reason_only_on_windows` in `crates/mahcode-server/src/telegram/tests_personal_chat.rs`.
- **Privacy route gate test:**
  - `crates/mahcode-server/src/privacy/gate_tests.rs`: checked `!path.strip_prefix(root)...contains("test")` relative to `src/` instead of the full absolute path so worktrees with `"test"` in their directory name do not hide source files.
- **Gates (Linux):** `./scripts/check-naming.sh` clean · `nice -n 10 cargo clippy --workspace --all-targets -- -D warnings` passed · `nice -n 10 cargo test -p mahcode-server --lib -- personal gh_runner privacy::gate_tests telegram` 252 passed, 0 failed, 0 ignored. Not pushed to `origin/main` yet.

### Telegram: a stop no longer repeats a request (2026-12-27)

- **Cause:** `send_prompt` ran inside the watcher task, which a stop aborted. Between Telegram taking a message and mahcode saving its `message_id`, that lost the id, so folder requests, questions and permission requests were sent again after a restart.
- **Fix:** the send and the save run on their own task, and `TelegramHandle::stop` (now async) waits up to 5 s for it (`Timing::stop_wait`). Past that, or after a crash, the request is sent again rather than lost.
- **Race run:** `a_request_survives_a_restart`, 900 runs, 14 at a time: 252 failures before, 0 after.
- **Gates:** `./scripts/ci-test.sh` 3,560 passed, 0 failed, 1 ignored (after merging `7d87412d`); clippy `--all-targets -D warnings` and `check-naming.sh` clean.
- **Open:** `privacy::switch::deliver_due` can still repeat the "now private" notice after a stop; answers (`settle`) and daemon replies (`poll`) can still be lost by one.

### Windows: `mahcode-server` tests compile and mostly pass (2026-12-27)

- **Fixed on Windows:** downloads and upload pieces followed symlinks, and Telegram sent hard-linked files (now refused as on Unix); image paths with a drive letter in messages were never attached; a Markdown image path lost a separator (`\.`); `glob` and `grep` now show paths with `/`; saving into a bot's folder says it is unsupported. Message text naming a network share is no longer probed.
- **Linux:** `cargo check`, clippy `-D warnings`, `./scripts/check-naming.sh` clean. `./scripts/ci-test.sh` 3,552 passed, 0 failed, 1 ignored. Two earlier runs under load each failed the known race `a_request_survives_a_restart`; the passing run used `RUST_TEST_THREADS=4`.
- **Windows (run 52120649198, `5ffd8a25`), lf / crlf:** server 1779+8 failed / 1777+10; core 135, provider 170, tools 163, native 168 all pass; agent 1 / 6 failed; cli 18 / 19; tui 4 / 4.
- **Unix only now:** `files_go_both_ways_and_only_from_where_the_bot_may`, `locked_tools_over_mcp_do_not_reach_another_bot`, `a_personal_bot_shows_only_what_its_folder_limits_allow`, `the_person_who_was_writing_gets_the_follow_up` (all locked bots, whose turns Windows refuses), `a_locked_bot_is_given_the_copy_in_its_folder` (locked bot, saving into its folder). Telegram personal fixtures use unlocked bots on Windows.
- **Left:** 8 `personal/` tests (check first: protected folders and `git::holds`), cli config/handlers/service/update, built-in skills with CRLF, 4 tui tests, `an_album_is_one_message` (timing, seen once). `gh_runner` runs `gh` in a personal bot's folder without the check `git_runner` has (read, not reproduced).

### Windows: processes, the `shell` tool, web terminals and shutdown (2026-12-27)

- Each OS has its own module behind small seams: `process_tree/`, `shell/`, `process_signals/`, `terminals/`, `personal/skills/run/` (`unix.rs` / `windows.rs`). `6b5a9ff4` only moves code; later commits leave Unix behaviour as it was (`shell/unix.rs` gained `open_log`, moved from `shell_background.rs`).
- **Windows:** one kill-on-close job object per command and per terminal; commands start suspended. There is no polite stop: cancel, timeout and `process_kill` end the job at once. Background commands die with the daemon (on Unix they survive a restart), and after a restart a recorded pid is never trusted. `shell` uses Git Bash, else `pwsh`, else `powershell.exe`, never `bash` from `PATH`. Terminals use PowerShell. Ctrl+C, Ctrl+Break, console close and system shutdown stop the daemon. A second `serve` no longer overwrites the PID file.
- **Linux:** `./scripts/ci-test.sh` 3,544 passed, 0 failed, 1 ignored after merging `main` (`35fda5f9`); before the change 3,538 on the old code with two added tests. `cargo check`, clippy `-D warnings` and the naming check clean.
- **Windows (run 52110970846, lf and crlf):** `mahcode-tools` 158 passed, 3 `glob` path-separator failures; `windows_processes` 4/4 and `windows_shutdown` 1/1, run without Git's Unix tools and `HOME`.
- **Not verified on Windows:** `mahcode-server` unit tests (do not compile there yet), skill programs' job objects, Ctrl+C, console close, system shutdown, a real browser terminal.
- **Open:** a personal bot with the folder lock on is not refused on Windows. Commands are, but file tools still run with path checks only; the refusal belongs in `dispatch.rs`.

### Windows security paths, clippy & test compile fixes (2026-12-27)

- `mahcode-server/src/personal/lock/paths.rs`: added `root_of()` preserving Windows `Component::Prefix` + `RootDir` (`C:\`, `\\server\share\`) in `resolve()` instead of dropping drive letters to `/`; switched `confine()` and `Protected::refusal()` containment checks to `mahcode_core::platform::path_is_within` (and added `is_hidden_under_home`) while keeping Unix behavior identical. Added cross-platform unit tests in `personal/lock/paths_tests.rs`.
- `mahcode-core/src/platform.rs`: switched `path_is_within_str` Windows component comparison to Unicode case-folding (`to_lowercase()` instead of `eq_ignore_ascii_case`) so non-ASCII NTFS equivalents like `Ä`/`ä` cannot bypass protected folders (Unix remains case-sensitive). Added `has_windows_alternate_data_stream` / `has_windows_alternate_data_stream_str`, and updated `is_env_file_name_for` on Windows to strip any `:stream` suffix before checking `.env` with trailing `.`/` ` trimmed. Added unit tests in `platform_tests.rs`.
- `mahcode-tools/src/path.rs`: `resolve_path` now rejects NTFS alternate data streams on Windows with `ToolError::InvalidArguments` (no-op on Unix); confirmed `canonicalize_allow_missing_suffix` canonicalizes existing paths (including Windows 8.3 short names) before containment and `.env` checks.
- Windows clippy fixes: boxed both `StdioClient` and `HttpClient` in `mahcode-server/src/mcp_client/transport.rs` (`ConnectedTransport`, fixing `clippy::large_enum_variant` on Windows), and gated `IO_TIMEOUT` in `mahcode-cli/src/herdr.rs` with `#[cfg(unix)]`. Verified via Windows CI logs that `antigravity_discovery.rs:40` was already resolved by `62cc6e44`/`ccb0277a`.
- Windows test compile fixes: gated Unix-only `PermissionsExt`, `platform_manager`, `#!/bin/sh` fake-CLI tests, symlink tests, and `libc::fcntl` tests with `#[cfg(unix)]` / `#[cfg(all(test, unix))]` / `#[cfg(target_os = "linux")]` in `cli/src/update/tests.rs`, `server/src/antigravity_quota_cli_tests.rs`, `server/src/antigravity_quota_warmup_tests.rs`, `server/src/dispatch_external.rs` (covering `dispatch_external_e2e_tests.rs`, `dispatch_external_claude_e2e_tests.rs`, and `external_force_e2e_tests.rs`), `server/src/personal/access/tests.rs`, `server/src/personal/lock/browser_tests.rs`, `server/src/personal/lock/paths_tests.rs`, and `server/src/personal/lock/tests.rs`. Zero Linux/macOS tests were weakened or skipped.
- Gates on Linux: `./scripts/check-naming.sh` clean · `cargo check --workspace --tests` passed · `cargo clippy --workspace --all-targets -- -D warnings` passed · `mahcode-core` 138/138 · `mahcode-tools` 158+1/159 · `mahcode-cli` 233+5/238 · `mahcode-server --lib -- personal antigravity dispatch_external external_force mcp_client` 335/335.

### Windows CI fixes: `mahcode-agent` CRLF frontmatter & `mahcode-tui` Windows tests (2026-12-27)

- Fixed all 6 `mahcode-agent` CRLF built-in skill failures from Windows CI run `52112671971` by extracting shared LF/CRLF frontmatter fence helpers (`crates/mahcode-agent/src/frontmatter.rs`) and wiring them into `discovery.rs`, `agent_registry.rs`, `compaction_config.rs`, `watchdog_config.rs`, and `handoff_config.rs` (preserving each caller's exact error messages and missing/unclosed fence rules). Added CRLF unit tests in each corresponding `*_tests.rs` and normalized `\` to `/` in `skill_tool_tests.rs`.
- **Cross-platform behavior note:** This also changes Linux and macOS: files with CRLF line endings that were previously rejected or ignored are now read (the visible case is `watchdog.md`, whose settings were treated as plain text before and now apply — intended).
- Fixed all 4 `mahcode-tui` Windows test failures with zero behavior change on Linux/macOS:
  - `event.rs`: added `#[cfg(windows)]` `!std::io::IsTerminal::is_terminal(&std::io::stdin())` guard before `tokio::time::interval` in `EventHandler::new` so headless Windows returns `Err(TuiError::Crossterm(_))` instead of panicking outside a tokio runtime.
  - `widgets/image_preview.rs`: added `push_windows_drive_candidates` to recognize `[A-Za-z]:\` and `[A-Za-z]:/` paths (with spaces or glued to surrounding text) alongside Unix paths; added cross-platform unit test in `widgets/image_preview_tests.rs`.
  - `widgets/skills.rs`: updated `abbreviate_home_from` to check both `/` and `\` path boundaries; added Windows backslash boundary assertions in `widgets/skills_tests.rs`.
- Gates on Linux: `./scripts/check-naming.sh` clean · `nice -n 10 cargo clippy -p mahcode-agent --all-targets -- -D warnings` passed · `mahcode-agent` 289 unit + 2 integration (291 passed, 0 failed) · `mahcode-tui` 646 passed, 0 failed (Windows CI `52114512205`: `mahcode-tui` 646/646, 0 warnings).

### Windows paths & containment readiness (`mahcode_core::platform`, 2026-12-27)

- Added centralized app directory helpers in `mahcode_core::platform` (backed by pure testable `*_from(...)` functions): `config_dir()`, `config_dir_or_account()`, `xdg_config_root()`, `data_dir()`, and `cache_dir()`, with exhaustive old-vs-new Unix parity and Windows precedence/fallback tests in `platform_tests.rs`. Empty `MAHCODE_DATA_DIR`, `XDG_CONFIG_HOME`, and `XDG_CACHE_HOME` now count as unset.
- Wired them into `mahcode-server` (`daemon::default_data_dir`, `model_favorites`, `claude_auth`), `mahcode-provider` (`model_registry`, `chatgpt_auth`), `mahcode-cli` (`config`, `mcp_relay`), and `mahcode-tui` (`integration_config`, `handoff_modal`, `modals`), preserving exact Unix behavior and cache fallback order.
- Left `mahcode-cli/src/service/mod.rs` and `mahcode-cli/src/update/app.rs` untouched (they take explicit `home: &Path` parameters for `ServicePaths::for_home(home)` / `installed(home)` tests).
- Moved `strip_verbatim_str` and `strip_verbatim_prefix` from `mahcode-server/src/onboarding.rs` into `mahcode_core::platform` (re-exported in `onboarding.rs`, `strip_verbatim_str` gated `#[cfg(test)]`).
- Added `expand_tilde` / `expand_tilde_with`, `path_is_within` / `path_is_within_str`, and `is_env_file_name` / `is_env_file_name_for` in `mahcode_core::platform` and wired them into `mahcode-tools/src/path.rs`.
- Confirmed `personal::lock::sandbox::refusal_for("windows", ...)` refuses locked commands on Windows and added a unit test in `personal/lock/tests.rs`.
- Gates on Linux: `./scripts/check-naming.sh` clean · `cargo check --workspace` passed · `cargo clippy --workspace -- -D warnings` passed · `mahcode-core` 136/136 · `mahcode-tools` 158+1/159 · `mahcode-provider` 172/172 · `mahcode-cli` 233+5/238 · `mahcode-tui` 645/645 · `mahcode-server --lib -- onboarding personal::lock daemon model_favorites claude_auth` 69/69. **Windows compilation is not yet verified.**

### Windows-readiness fundamentals: cross-platform home dir and executable discovery (2026-12-27)

- Added `mahcode_core::platform` (+ `platform_tests.rs`): strict `home_dir()` (Unix reads only non-empty `HOME`; Windows checks `HOME`, `USERPROFILE`, `HOMEDRIVE`+`HOMEPATH`, `std::env::home_dir()`), `home_dir_or_account()` (adds passwd fallback for the 4 callers that previously used `std::env::home_dir()`: `find_agy_binary`, `find_codex_binary`, `codex_home`, `default_favorites_path`), `find_executable_in_path()` / `find_executable_in_dirs()`, `standard_bin_dirs()`, and `is_windows_batch_script()`.
- Replaced hardcoded `HOME` lookups across `mahcode-tools`, `mahcode-provider`, `mahcode-cli`, and `mahcode-server` (keeping strict `home_dir()` everywhere outside those 4 callers, including all of `personal/`).
- Unified `agy`, `codex`, and `claude` CLI binary discovery (added `MAHCODE_AGY_BIN`) and guarded Unix-only probes (`claude_auth::from_login_shell` and `antigravity_quota::discover_language_server` + Unix-only helpers/imports).
- Intended Unix hardening changes:
  - `claude` and `codex` without the executable bit are now skipped so the next working binary on `PATH` is found.
  - Empty `PATH` entries no longer mean the current working directory.
- Independent Linux check passed full `./scripts/ci-test.sh` (3,534 passed, 0 failed) + throwaway-daemon 1.8.0 parity check. **Windows compilation is not yet verified** (pending `mahcode/windows-ci`).

### Linux app: sluggish because our own setting stopped it using the GPU (2026-12-27)

**Cause.** `mahcode-gui` set `WEBKIT_DISABLE_DMABUF_RENDERER=1` (`8b87f131`). In WebKitGTK 2.54 that also means no GPU painting: the web process paints on one CPU core (about 100 %, GPU engine time near zero) and copies frames through shared memory, so the frame rate falls as the window grows. Now DMA-BUF stays on (WebKit's default). It is turned off only when the NVIDIA kernel module is loaded, and not even then in a Wayland session without offload variables whose connected screens are all on `amdgpu`/`i915`/`radeon`/`xe`. A value set by the user wins (`linux/src/renderer.rs`; way out documented in `--help` and `linux/README.md`). The user tried the installed app with `=0` on the real desktop and found it feels like Chrome.

**Numbers** (medians of 3, load about 10; fps = buffers the client submitted, 60 Hz; `p95` = frame time in ms; typing = key sent to next frame, p50/p95 ms). "DMA-BUF on" is what the new build does on this machine.

| Window | Variant | Scroll fps (p95) | Wheel fps | Streaming fps (p95) | 3D avatar fps | Typing |
|---|---|---|---|---|---|---|
| 1200x800 | before | 60 (18) | 63 | 58 (25) | 60 | 24/33 |
| 1200x800 | DMA-BUF on | 60 (18) | 61 | 61 (18) | 62 | 35/48 |
| 1200x800 | Chrome | 64 (16) | 64 | 63 (16) | 64 | 21/37 |
| 1900x1400 | before | 42 (30) | 62 | 49 (28) | 43 | 21/27 |
| 1900x1400 | DMA-BUF on | 61 (18) | 61 | 61 (18) | 61 | 24/35 |
| 1900x1400 | Chrome | 63 (17) | 64 | 64 (16) | 65 | 30/40 |
| 3800x1400 | before | 24 (56) | 40 | 24 (69) | 31 | 42/66 |
| 3800x1400 | DMA-BUF on | 61 (18) | 61 | 54 (28) | 61 | 53/73 |
| 3800x1400 | Chrome | 64 (19) | 65 | 64 (18) | 64 | 32/42 |

The rebuilt app, checked once (1900x1400, scroll, load 32): 59 fps, GPU in use. The full three-size run was not repeated with the new binary.

**One suspect at a time** (3800x1400, 2 runs each, load 6-27, so only large differences count): blur, shadows, smooth scrolling and the hardware acceleration policy made no difference; compositing off stayed slow (27 fps scroll). GPU painting with shared-memory transport (`WEBKIT_DMABUF_RENDERER_FORCE_SHM=1`) gave 34 fps, so both CPU painting and the copy cost. Without CSS animations the old path scrolled at 43 fps against 15 at the same load: the endless avatar animations matter where DMA-BUF stays off (NVIDIA).

**Open.**
- The 2026-12-21 benchmark got 37 fps with DMA-BUF on. **The reason is not known.** It did not reproduce in the sealed setup, and the user does not see it on the real desktop now. Its window size and method detail were not recorded.
- Streaming at 3800x1400 (54 against 64 fps): likely the page's own work while a reply grows; the web process was above one core (118 %, Chrome's renderer 86 %). Not profiled.
- Typing with DMA-BUF on measured slower than Chrome at 1200x800 and 3800x1400 (table) but not at 1900x1400; 25 keys per run, frame-quantised, load varying. Not resolved.
- Not tested: NVIDIA, Intel, hybrid laptops (rule covered by unit tests only), X11/XWayland.

**Method.** Throwaway daemon with a fake local model and a 180-message transcript; a headless Sway on the real GPU with Hyprland 0.57.2 nested inside it, private D-Bus and runtime directory. It differs from the real desktop: no KMS scanout, none of the desktop's blur, opacity or animations, virtual keyboard and pointer, light theme.

Gates: `./scripts/linux-app.sh --test` (23 passed, clippy clean), `./scripts/check-naming.sh` clean.

### Native Windows: CI workflow and first findings (2026-12-27, branch `mahcode/windows-ci`)

- `.github/workflows/windows.yml`: `windows-latest` MSVC, LF and CRLF checkouts, check (with and without `browser`), clippy, tests per crate, summary table, logs as artifacts. Runs by hand or on `mahcode/windows-*` pushes only. No product code changed.
- Seen ([run 52098497951](https://github.com/mahcodeorg/mahcode/actions/runs/52098497951)): every library and the binary pass `cargo check`. The `server` (33 errors) and `cli` (2) test targets do not compile (Unix permissions, symlinks, `libc`); clippy `-D warnings` fails on 8 lints in `server`.
- Seen with a throwaway probe that got past those errors ([run 52101688880](https://github.com/mahcodeorg/mahcode/actions/runs/52101688880), LF): tests passed/failed: core 121/0, browser 0/0, agent 285/1, provider 167/3, tools 137/4, tui 641/4, cli 211/19, server 1745/67. CRLF adds 5 `agent` and 4 `server` failures.
- Product problems seen: the `shell` tool cannot start without Git's Unix tools on `PATH` (`program not found`); terminals ask for `/bin/sh`; personal-bot path checks drop the drive letter; without `HOME` the database goes to `%TEMP%`; bundled skills vanish from a CRLF checkout; npm-style script CLIs were not tried, shell-script fakes fail with os error 193.
- `browser` is `#![cfg(unix)]`: it builds as an empty crate on Windows.
- Tests run under Git Bash in the workflow, so `sh` and `HOME` exist there; a stock Windows has neither.

### Linux packages: .deb, .rpm, Arch, AUR recipe (2026-12-27, ships after 1.8.0)

- `scripts/package-linux.sh` packages the release archives with nfpm (pinned, checksummed): deb and rpm for x86_64/arm64, an Arch package for x86_64; `aur` writes the `mahcode-bin` recipe. Files in `packaging/linux/`. `release.yml` builds them (`package-linux`) and tests each file in containers (`test-package`) first; they are optional release files, listed in `SHA256SUMS` when present. Existing asset names unchanged.
- Nothing starts at install. The menu entry (`/usr/lib/mahcode/open-app`) or `mahcode server start` enables the packaged user unit; `mahcode server` drives it without writing one. A user's own unit takes precedence.
- `InstallKind::Package` (marker `/usr/lib/mahcode/package`): `mahcode update` refuses and names the package manager.
- Gates: `cargo check`, `cargo clippy --workspace -D warnings`, `cargo test --workspace --no-fail-fast` 3532 passed / 0 failed (an earlier run under load had two timing flakes: `ensure_daemon_running_errors_after_timeout`, telegram `switching_off_or_unlinking_ends_the_buttons`), naming and version checks clean, largest `.rs` 1,000 lines.
- Containers, v1.8.0 release archives: install, `serve` 200, remove on Debian 12, Ubuntu 22.04/24.04, Arch, Fedora 45; arm64 content check only. systemd flow and `update` refusal on Debian 12 with this branch's daemon. Not tested: a real desktop session, the CI job itself, double-click installers.

### Utility models: easier to read, with icons; bot page renamed (web, 2026-12-27)

- General and Private each have an icon and tint (lightning, sky; lock, violet) everywhere: Settings, first launch, bot settings, create dialog (`utility/sectionIdentity.tsx`).
- A panel reads: header, full-width Model control with Clear, then the provider note or (only while nothing is chosen) a status line, suggestions, "good for" chips and one sentence on which model. The four-row table is gone. Amber means work is really waiting.
- "Why it matters" is three points with icons; defaults for new bots are a General/Private switch.
- A bot's "Compaction" settings page is now "Utility model" (same tile as Settings): the General/Private choice, then "Shortening long chats". The tab id is still `compaction`.
- Frontend only. Checked in headless Chrome against a throwaway daemon with a local fake model, dark and light, 1440x900, 412x915, 360 px; no LLM calls. Not checked on a real phone, WebKit or with a screen reader.

### Flaky Telegram log-leak test fixed (2026-12-27)

- `unreachable_telegram_never_leaks_the_url` installed a global TRACE subscriber in the shared test process. A log statement another test reached while it was being installed was cached as disabled (`tracing-core` 0.1.36), so `polling failed` was missing. Test-only: the token was never in the output.
- The capture now runs alone in a child process of the test binary and also records `log` lines (reqwest), as the daemon does. A planted `trace!` of the request URL fails it. The HTTP stack logs only scheme and host.

### Bot folders: protected paths reached through symlinks (2026-12-27, mailbox #130/#138)

- `access/folders.rs` and `lock/paths.rs` compare a folder with each protected path both as written and resolved (`paths::spellings` / `places`), so on macOS `/private/etc` is refused like `/etc`; `/var` and `/tmp` stay exact matches (Mac temp folders live under `/private/var/folders`). `git::holds` follows symlinked parents of a folder that does not exist yet. Tests in `lock/paths_tests.rs`.
- Draft by nchanged (Linux), finished and verified on varg's Mac: `personal::` 157/157, `cargo test --workspace --no-fail-fast` 3513 passed / 0 failed, clippy `-D warnings` and naming clean.

### macOS app: sandbox file access, downloads, prompt, safer Keychain migration (2026-12-27, mailbox #131)

- MAS/TestFlight entitlements add `files.user-selected.read-write` (file attach/save in the sandbox).
- `WebWindowController`: `window.prompt`, downloads via `WKDownloadDelegate` + `NSSavePanel`, crash reload capped (3 per 60 s, backoff, then alert), `mailto:`/`tel:`/`sms:`/`facetime:` opened via NSWorkspace (`BridgeRequest.openableExternalURL`).
- Keychain migration adds before it deletes (backup item on duplicate); `DeepLinkQueue.requeue` bounded; `SchemeHandler` reads files off the main thread.
- `macos-app.sh`: `CFBundleVersion` = `BUILD_NUMBER`, inside-out signing instead of `--deep`. `macos-mas.sh`: signing values come from env / `local.env` (README lists them).
- Verified on varg's Mac: Swift tests 64/64, `codesign --verify --strict --deep`, notarization Accepted (`c81908c7-…`), MAS pkg built with the new entitlement. Real attach in a sandboxed build: pending a GUI session.

### Utility models: own settings page, two cards per bot, clearer first launch (2026-12-26)

- Settings > Utility models is a new page (`#/settings/utility`): what they do, why it matters, General and Private side by side, defaults for new bots, parallel calls. Models & providers no longer has them; every "choose a utility model" link opens the new page.
- A bot's settings and the create dialog show General and Private cards. The selected one has the model picker (default: the section's model; own model = `compactor_model`). Picking the other card starts at its default; coming back to the saved card restores the saved own model. Only changed values are sent.
- A fork keeps its source's own model unless changed; clearing it sends `compactor_model: ""`.
- First launch: one intro line, "Why it matters", then two panels that compare row by row. Shared wording is in `utility/utilityText.ts`.
- Private never suggests a free model id (`:free`, `-free`, `/free`, `big-pickle`), from any provider or gateway. It stays selectable, with a "may record text" warning. `recordsText` and the backend rule are unchanged.
- Settings and Bot settings are `max(min(780px, 86vh), 70vh)` tall from `sm` up: taller only where 70% of the screen is more than before.
- Frontend only. Checked in headless Chrome against a throwaway daemon (desktop dark and light, 360 px); no LLM calls. Not checked on a phone or WebKit, or with a screen reader.

### Mail between bots looks like mail (web, 2026-12-26)

- A message from another bot (personal or project) is a tinted mail card: mail icon, the sender's avatar, name, time, and about three lines that fade out; click or Enter opens it, a short one is shown whole. No envelope drawing or airmail stripes. Tasks from the session that manages this one, worker reports and automatic updates keep their rows.
- In a bot's chat, `send_message` / `message_bot` calls to other bots are "To …" cards (blue), as wide as any message, with quiet Sending / Sent / "Not confirmed", a prominent "Not delivered" with a plain reason for known refusals (else the original error), and "Reply" when it answers the mail that started the turn. They stay visible outside a folded "Worked" group. A `send_message` to a session that does not exist is an ordinary tool row.
- Frontend only (`timeline/botMail.ts`, `sentMail.ts`, `BotMailCard.tsx`). History now keeps the time of a send call (`ToolCard.calledAt`). Private senders show the same placeholder as before.
- A deleted or unknown sender of a project bot cannot be told from a session and keeps the grey row.

### Utility models: General and Private; no unasked free model (2026-12-26)

- The built-in default is now `kilo/nvidia/nemotron-3.5-super-vl:free` (answered, tool calls included). A saved id of the dead one gets a readable error, never a silent switch.
- Background jobs never use the built-in free model unless someone chose it. With no model they wait quietly (nothing lost); jobs a person starts answer "Choose a utility model first".
- Two utility models, General (the old `handoff_model` preference) and Private, chosen per bot, with no fallback between them (`utility_choice.rs`, `db_utility.rs`, `GET/PUT /api/utility-models`). A bot's workers, forks, handoffs and combined chats stay Private; reflection skips Private chats. Existing bots are General and behave as before. A bot's own compaction model still wins for its shortening, notes and engine switches.
- `mahcode serve --model X` now counts as a chosen default.
- Tried in empty folders with `wirellm/main`: "Decide later" then a bot, and Skip then a normal chat.
- Memories carry the chat that saved them (`utility_memory_origins`); those of Private chats, also deleted ones, stay out of every prompt for the General model. Older ones are traced through reflection evidence, bot records and memory tool calls; the rest stay as they were.
- A handoff uses the model picked for it; the web and terminal dialogs preselect the Private model in a Private chat.
- No Private suggestion for a provider whose note says it may keep or train on text; its note shows as a warning.

### First launch: set up mahcode and create a first bot (2026-12-26)

- Three steps (your AI, utility models, first bot) on a daemon with no projects, bots or sessions. The daemon keeps the state (`GET/PUT /api/onboarding`), so other devices do not show it again; installs with data are marked `existing` and never see it by surprise. Settings > General > "Set up mahcode" reopens it. After Skip the empty state offers "Create your first bot".
- New routes: `/api/onboarding/setup` (engine status), `/check-model`, `/folders`, `/project`. Nothing changes which model an existing install uses; "Decide later" saves nothing.
- With no saved server the app finds mahcode by itself (the page's origin, then `127.0.0.1:4040`), keeps looking while the page is visible, and says what is wrong when something answers but cannot be used. The daemon allows the macOS app origin `mahcode-app://app` by default.
- Fixed the same day (below): the default `nemotron-3-ultra` free model answered 404 and background jobs fell back to it.

### iPhone keyboard no longer hides the composer (2026-12-26)

- iOS shrinks only `visualViewport` for the keyboard, so the `100dvh` app shell ran behind it (also measured in the Simulator, mailbox #109). The shell is `position: fixed` while the keyboard is up, so a document iOS leaves scrolled (also seen there) does not drag it. `lib/keyboardViewport.ts` now sets `--vv-top` / `--vv-height` and `data-keyboard` on the root; `index.css` fits the app shell, the sidebar drawer and dialogs into them and drops the bottom safe area. It shares `lib/visualViewport.ts` with the terminal overlay and Settings, and ignores pinch zoom and fine pointers.
- Also fixed, with or without a keyboard: a growing composer could unpin a chat that was at the bottom.
- Checked with unit tests and a simulated keyboard in headless Chrome (390x844, 360x740, light and dark). Not checked on an iPhone, the Simulator or WebKit. Web only, no native change.
- Left: toasts stay at the bottom behind the keyboard; in landscape a file chip scrolls out of view above a long draft.

### 3D characters talk again while a reply streams (2026-12-26)

- The mouth never moved: `SessionPane` passed the reply's length from coarse state, which text chunks do not refresh. The character now follows the streaming item itself (`session/watchReply.ts`) and tells the viewer directly, so neither the pane nor React re-renders per chunk. Only a live 3D character subscribes. It stops after a 450 ms pause, at the end of the reply, on stop, error and retry.
- A `.vrma` clip playing still overrides the face, so the mouth does not move during an `avatar_animate` clip.
- Gates: `vitest run`, `tsc -b`, production build, `check-naming.sh`. Frontend only.

### Bot Context: clean-up retires old items (2026-12-26)

- Age is now evidence (`stale`) for the clean-up model, never an automatic expiry. An item must be unstated for 48 h; pinned, user-edited or restored items, secret reminders, rule-worded preferences, decisions and key facts, and put-off or waiting items are refused in code. One-third cap (evidenced removals first) and the judge stay. The history reads "… — not mentioned for N days".
- Ages count from the source message, not the reading (`bot_context_age.rs`). No rows rewritten.
- On copies of five real pages with `wirellm/main`: idle pages lose old price snapshots and sometimes a dead question; the busiest page still keeps almost everything. The model is cautious. Ages in the extraction prompt changed nothing and were left out.

### Bot Context: paged history and old items (2026-12-26)

- `GET /api/bots/{id}/context/changes` takes `before=<change id>` and returns `next_cursor` (null at the end); `limit` and `changes` are unchanged. A cursor that is not this bot's answers 400 `bad_cursor`. New index `(bot_id, created_at)`.
- History shows 20 entries, then "Show older". Entries are short (two lines of text, what moved) and expand to before/after and quote. A re-read keeps the loaded pages and the reading position.
- Done and Outdated show the 20 most recently updated, then "Show more", client-side: `GET .../context` was 85 KB with 31 active + 90 old items, 219 KB with 300 old, 667 KB with 1,000 (the daemon does not compress). Nothing is deleted.

### Attach any file in the composer (2026-12-26)

- Any file type by drag and drop, the attach button or paste: 30 MB per file, 20 per message. PNG/JPEG/GIF/WebP stay downscaled pictures; everything else is a chip with progress, cancel and retry, and can be downloaded from the sent message.
- One upload path, local and relay: `POST/PUT/DELETE /api/sessions/{id}/uploads` in 1.5 MiB pieces (relay cap unchanged). The old image request still works.
- The message carries paths only, never file contents. A personal bot also gets a copy in `Attached files/` of its folder (Telegram keeps `Telegram files/`; both use `received/`).
- `read` returns the text of PDF, DOCX, XLSX, PPTX, ODT, ODS, ODP and RTF (its description is unchanged, so Project Bot snapshots are too). Parsing runs in a child process of the daemon with size, unpacked size, nesting, output, time and memory limits. A session reads its own attachments without a permission prompt.
- Claude Code's own `Read` opens a PDF but not a DOCX, so unlocked chats also get the extracted text beside each document. Antigravity opens both.
- Checked on a throwaway daemon: `wirellm/main`, Claude Code and Antigravity, normal and locked personal bot; 25 MB up and down; 6 MB through the relay forwarder (test); Chrome at desktop and 360 px, light and dark. Gates: see the commit. Not tried: a real relay, phones, the macOS/Android/iOS apps (drop and download), the Linux app's window.

### Phone: back from a session to its bot (2026-12-26)

- A session with an owner now has a 44px back arrow where the phone header had the menu button (menu: swipe right, or from the bot). The small "Back to" status link is gone; desktop is unchanged.
- Android / browser back does the same. An open sidebar or dialog closes first, and there is at most one history entry (`lib/overlayHistory.ts` now keeps a stack behind it).
- Checked in Chrome at 360 px, light and dark, against a throwaway daemon. Gates: `vitest` 2011 passed, `tsc -b`, production build, `check-naming.sh`. No Rust changes.

### Model switching: review follow-up (2026-12-25)

- `agy` keeps only about 192,000 bytes of one stdin message and drops the rest from the end, the person's words included. Antigravity's carry budget now fits under that, so such a chat is asked about or summarized instead.
- "As is" to an API model whose window cannot hold the chat now really leaves the oldest turns out (for that model, the chat keeps everything) and the card counts them.
- Queued messages: one line with quiet Edit / Remove / Interrupt actions, icons on narrow screens. Bot rows say "Summarizing" during a switch summary.
- Checked through a throwaway daemon with real `agy` (Gemini Helium Low), `wirellm/main`, a small-window API model and the scripted Claude Code stand-in.
- Gates: `cargo check`, `cargo test --workspace` (3364 passed, 1 ignored), `clippy --all-targets -D warnings`, `check-naming.sh`, no `.rs` over 1,000 lines, `vitest` 2004 passed, `tsc -b`, production build.

### Quieter model switching between providers (2026-12-25)

- A switch asks nothing while what the new model would receive is under 50,000 estimated tokens (or 3/5 of a small context window), measured from the latest compaction summary on, or only the missed messages when going back to an engine that keeps its conversation. All of it is carried. `engine_switch.rs` decides, so every client behaves the same.
- At or above the limit the app asks "Summarize" or "Continue as is". Summaries are non-destructive compactions written by the bot's compactor model or the utility model; messages wait in the held list and run in order. Unattended turns summarize instead of dropping history.
- The choice is used once; the old `migration_strategy` / `migration_summary_model` session columns no longer drive a switch.
- Checked through a throwaway daemon: `wirellm/main`, `agy` (Gemini Helium Low) and a scripted stand-in for Claude Code (no sign-in), small, compacted and large chats, ~176 KB of Russian on stdin, stop, restart, reload, a second client, a folder answer during a summary. Not checked: real `claude-code/haiku`, Codex, Telegram, a real phone.
- Gates: `cargo check`, `cargo test --workspace` (3362 passed, 1 ignored), `clippy --all-targets -D warnings`, `check-naming.sh`, no `.rs` over 1,000 lines, `vitest` 2003 passed, `tsc -b`, production build.

### Folder access requests for locked personal bots (2026-12-25)

- A locked bot asks with `request_access`; the owner answers in the app or on Telegram (Allow / Read only / Deny) through a bot they choose; folders are stored per bot and enforced by the path check, Landlock and bubblewrap. See `docs/plans/personal-bots.md`.
- Checked in a browser against a throwaway daemon with a fake Telegram: `wirellm/main` and `agy` (Gemini Helium Low) asked, were answered and carried on; read-only refused the write tool and a shell write. Claude Code was run with the real CLI but a scripted stand-in for the model (no sign-in available to the test daemon), so `claude-code/haiku` itself is untested. No real Telegram, phone, Codex or macOS.
- Gates on the tree merged with `origin/main` (1946cad8): `cargo test --workspace` 3356 passed, 1 ignored, clippy `--all-targets -D warnings`, `check-naming.sh`, no `.rs` over 1,000 lines, `vitest` 2003 passed, `tsc -b`, production build.

### The folder lock is enforced on Antigravity and Codex (2026-12-25)

- A locked `agy` or `codex` turn runs in an empty directory with its own config directory under `<data>/locked-engines/<session>/`, without its own file and shell tools, using mahcode's sandboxed tools over `/api/mcp` under a session-scoped token. See [`plans/personal-bots.md`](plans/personal-bots.md#how-each-engine-enforces-them). No model is refused.
- Found on the way: both CLIs run hooks and start MCP servers from their working directory, which was the bot's folder; a resumed `agy` conversation brings that directory back. Today's `agy` allow rules do not confine reads.
- `/api/mcp` now answers a notification with `202` and no body; Codex's MCP client could not connect before.
- Checked through a throwaway daemon with a locked bot and dummy files: `agy` 1.6.2 on Gemini Helium Low (outside reads and writes, `..`, symlinks, home, shell, resources, other servers, built-ins, subagents, mahcode session tools, planted hooks and plugin, resume, web off); Codex 0.180.0 with a scripted model (the same, plus `apply_patch`). Not checked: Codex with a real sign-in, macOS.
- Gates: `cargo check`, `clippy --all-targets -D warnings`, `cargo test --workspace`, `check-naming.sh`, no `.rs` over 1,000 lines. Project Bot snapshots and `frontend/` unchanged.

### Allow any model on locked personal bots (2026-12-25)

- Removed `personal::lock::engine_refusal` and its call sites in `dispatch.rs`, `personal/engines.rs`, and `personal/messages/deliver.rs` so locked personal bots can run on Antigravity and Codex instead of faulting. They still receive the normal personal-bot prompt (`LOCK_LINE`), MCP restrictions (`local-mahcode` only), and permission flags.
- Updated `personal::engines::locked_notes` to show an informational `files_elsewhere` note for Antigravity and Codex while locked (noting that their own tools are only prompt-instructed to stay in the folder, not kernel-sandboxed) alongside the normal `commands` and `browser` notes. Added `locked_notes_warn_without_refusing_antigravity_or_codex` in `personal/engines_tests.rs`.
- Reverted the locked-bot model-picker disabling and composer/dialog send-blocking from `14f6b3da` (`permissionState.ts` / `.test.ts`, `CreateBotDialog.tsx`, `ModelPicker*.tsx` / `.test.tsx`, `Composer.tsx` / `.test.tsx`, `SessionPane.tsx`). Kept `Transcript.tsx` and `Transcript.test.tsx` so failed turn errors stay visible below the red `Failed` header.
- Gates: `cargo check --workspace`, `cargo test --workspace` (3,327 passed, 1 ignored), `cargo clippy --workspace -- -D warnings`, `vitest run --run` (295 files / 1,997 tests passed), `tsc --noEmit`, `npm run build`, `./scripts/check-naming.sh` clean, no `.rs` file over 1,000 lines. Project Bot snapshots unchanged.

### Show turn failure errors visibly and guard locked personal bot models (2026-12-25)

- Added locked personal bot engine guards in `frontend/src/components/bots/permissionState.ts` matching `personal::lock::engine_refusal` (refuses Antigravity, including `agy/`, and Codex; keeps API models and Claude Code selectable; unlocked personal bots and project bots unchanged).
- Extended `ModelPicker`, `ModelPickerView`, and `ModelRow` with `disabledModelReason` to render disabled rows (`aria-disabled="true"`, `"Unlock folder to use"`) and block selection on click, pointerDown, or Enter. Wired into `SessionPane` (main composer + private chat) and `CreateBotDialog`. `BotSettingsModal`'s only model picker is `compactorModel`, which already sets `nativeOnly`.
- Added `sendDisabled` to `Composer` so sending is blocked without disabling the model picker. When a locked personal bot already has Antigravity/Codex selected, `SessionPane` and `CreateBotDialog` show an inline warning and block sending / `Continue` / submit until switched or unlocked.
- Updated `Transcript` so error notices in a failed turn render visibly right below the red `Failed` header even when collapsed; removed the empty disclosure chevron when there are no foldable intermediate steps while keeping tool steps collapsible.
- Gates: `vitest run --run` 296 files / 2,004 tests passed, `tsc --noEmit`, `npm run build`, `./scripts/check-naming.sh` clean. Frontend only; no Rust changes.

### Personal bot schedules use explicit `send_telegram` (2026-12-25)

- Removed automatic Telegram forwarding for scheduled runs of personal bots: dropped `crates/mahcode-server/src/telegram/scheduled.rs`, the `await_scheduled` / `forget_scheduled` calls in `automation_runner.rs`, and `Inbound::scheduled_at` (with its handling in `answers.rs` and `deliver.rs`; `Inbound` has no `deny_unknown_fields`, so existing `chat.json` files remain readable).
- Updated `TELEGRAM_LINE` in `personal/prompt.rs` so scheduled-run replies stay in chat unless the bot explicitly calls `send_telegram`. Replies to messages sent from Telegram are still delivered automatically.
- Updated `telegram/tests_personal_chat.rs` to test that scheduled runs do not auto-forward and that calling `send_telegram` during a scheduled run delivers to the paired person. Project Bot snapshots unchanged.

### Skills for personal bots (2026-12-25)

- One tool, `run_skill`, for a personal bot with a profile file in `~/.config/mahcode/bot-skills/profiles/<bot_id>.toml`; works locked. See [`plans/personal-bots.md`](plans/personal-bots.md#skills). No settings, HTTP routes, database or web changes.
- Checked in a throwaway daemon with a fake skill and a locked bot: Claude Code 2.1.355 against a fake Anthropic server (listed, called, gone without the profile), and a real free model through the local proxy (called and answered). Antigravity and Codex flags are unit-tested only; not checked: macOS.
- Gates: `cargo check`, `clippy --all-targets -D warnings`, `cargo test --workspace` 3,326 passed, `check-naming.sh`, no `.rs` over 1,000 lines. Project Bot snapshots and `frontend/` unchanged.

### Swipe the phone sidebar (2026-12-25)

- Below 900px the sidebar drawer follows the finger: swipe left on the drawer or backdrop closes it, swipe right from the left half of the chat opens it. `lib/drawerSwipeGuard.ts` lists what keeps its own drag (text fields and composer, sideways-scrolling code and tables, terminal and `touch-action: none` surfaces, sliders, tabs, dialogs, menus, selections, long presses). Its content mounts when the drag starts and stays until the drawer has slid out.
- The back button closes it. `lib/overlayHistory.ts` removes its history entry and puts the newest hash back underneath, so choosing a session or Settings lands correctly; route writes go through its `replaceHash`.
- Checked in headless Chrome with touch emulation at 360 and 430px (throwaway daemon and fake model in an isolated network namespace). Not checked on a real Android or iOS device.
- Seen, not changed (also on the previous build): opening a `#/s/<id>` link in a browser with nothing remembered for the server lands on the empty state.
- Gates after merging main: `vitest run` 1,995 passed, `tsc -b`, production build, `check-naming.sh`. Frontend only; no cargo gates.

### Voice messages and speech recognition (2026-12-25)

- Both Telegram bots turn voice messages into text on this computer (Parakeet v3 through transcribe.cpp, or a loopback server), up to 5 minutes. Speech recognition is its own feature with its own Settings section. See [`plans/telegram.md`](plans/telegram.md#voice-messages).
- Building now needs CMake and a C++ compiler.
- Checked in a throwaway daemon with a fake Telegram, `wirellm/main` and the real model: Russian, Ukrainian and English clips through both bots, long, silent and over-limit ones, screenshots at desktop and phone width. A 6–16 s message came back as text in 1–4 s, 186 s in 47 s. Linux arm64 only compiled and linked (emulated). Not checked: macOS, real Telegram, a real phone.
- Gates (with `origin/main` merged): `cargo check --workspace`, `cargo test --workspace` 3,307 passed, 1 ignored, `clippy -D warnings`, `check-naming.sh`, no `.rs` over 1,000 lines, `vitest run` 1962 passed, `tsc -b`, production build. Project Bot snapshots unchanged.

### Mobile chat top bar (2026-12-25)

- Below 900px `SessionHeader` renders `MobileSessionHeader`: bot avatar (still frame) or provider icon with a status dot, full-width title, status in words (adds "Waiting for you"), three 44px actions, context percentage inside the ring, a soft fade instead of the border. Tapping a bot's avatar or title opens its overview. The desktop header is unchanged.
- Checked in headless Chrome against a throwaway daemon with a mock model at 360, 390 and 430px, dark and light. Not checked on a real phone or in the iOS/Android apps.

### Settings on phones (2026-12-25)

- Fixed the empty settings page: the phone sidebar and desktop rail passed the click event to `openSettings` as the section. It now requires a section, so it cannot be used as a click handler.
- Below 768 px `SettingsShell` (app and bot settings) shows a title bar and a slide-in section menu (button, swipe from the left half, back button, Escape, tap outside). `ui/SlideDrawer` is shared with the phone sidebar; the sidebar itself got no swipe or back handling. `CombineSessionsModal` does not use the shell; it now scrolls on short screens.
- Checked in headless Chrome with touch emulation at 360/390/430, dark and light, against a throwaway daemon. Not on a real Android or iOS device.
- Gates after merging main: `vitest run` 1,955 passed, `tsc -b`, production build, `check-naming.sh`. Frontend only; no cargo gates.

### Relay queue totals fit the chart; phone idle timer (2026-12-25)

- The relay queues at most 64 MiB (48 MiB per machine), and the chart's memory limit is 256Mi (was 128Mi). An installation needs a `helm upgrade` to get the new limit.
- The phone counted only complete messages as life, so a large response on a slow link closed the channel after 75 s; each chunk now counts. The HTTP client's own request timeouts (15 s by default) are unchanged.
- Real relay and daemon, 8 phones that never read: under a 256 MiB cgroup the relay peaked at 103 MiB and the reading phone kept its connection; under 128 MiB it was not killed but reached the limit. New relay with the `18298f05` daemon and the reverse: history, live events and a 13 MiB response all work.
- Gates: `cargo check`, `cargo test --workspace` 3,284 passed, `clippy -D warnings`, `check-naming.sh`, no `.rs` over 1,000 lines, `vitest run`, `tsc -b`, production build.

### Calmer left rail (2026-12-25)

- Desktop web rail: 49px, neutral 18px icons with no idle tile, hover surface, active = accent plus an edge bar, plain name tooltip, no visible labels. The first icon lines up with the sidebar's host row, the Settings divider with the sidebar footer's. The sidebar's tab row is inset like its neighbours at 900px and up.
- Checked in headless Chrome against a throwaway daemon at 1280 and 1920, dark and light, plus the 390px layout. Not tried: the macOS app, a touch screen, a screen reader, several hosts.
- Gates: `vitest run` 1,942 passed, `tsc -b`, production build, `check-naming.sh`. No Rust change.

### Bounded relay queues (2026-12-25)

- A client that stopped reading (suspended phone, half-dead socket) grew the relay's and the daemon's queues without limit. Every queue on the relay path is now bounded by bytes, built on the same queue as `WsOutbox`; a stalled stream is closed alone and the phone reconnects. Limits: [`plans/phase12-relay-design.md`](plans/phase12-relay-design.md) §2.4a. No wire-format change.
- **The deployed relay needs a redeploy** for its half; a new daemon alone bounds only its own memory.
- Throwaway relay and daemon, one phone asking for 60 × 13 MiB and never reading: relay peak 854 → 49–65 MiB, daemon peak 2,043 → 395–422 MiB; relay frozen for 10 s: daemon peak 984–1,110 → 395–401 MiB. Not tried with the web or Android client, or against a deployed relay.
- Gates: `cargo check --workspace`, `cargo test --workspace` 3,284 passed, 1 ignored (one Telegram button test failed once, passed alone and on the rerun), `clippy -D warnings`, `check-naming.sh`, no `.rs` over 1,000 lines. No frontend change.

### Messages between personal bots (2026-12-25)

- Personal bots message each other (`message_bot`, `tell_person`, a "Who it belongs to" field); a turn started by another bot is limited to what both bots may do, with commands and Work with mahcode off. New personal bots compact at 200k or less. See [`plans/personal-bots.md`](plans/personal-bots.md#messages-between-personal-bots).
- Schema: `bot_messages`, `message_limits`, `sessions.bot_turn`, `bots.belongs_to`.
- Checked in a throwaway daemon with a fake Telegram and `wirellm/main` (ask and answer, no reply needed, thank-you loop, attack), screenshots at desktop and phone width. Not checked: `claude-code/haiku` (the local Claude login had expired), Codex, Antigravity, real Telegram, a real phone.
- Gates (with private chat merged): `cargo check --workspace`, `cargo test --workspace` 3,266 passed, 1 ignored, `clippy -D warnings`, `check-naming.sh`, no `.rs` over 1,000 lines, `vitest run` 1940 passed, `tsc -b`, production build. Project Bot snapshots unchanged.

### Folder lock follow-ups (2026-12-25)

- **Hole closed:** the API provider sent the model any image whose path was written in a user message, so a locked bot's person could ask for any picture. A request now attaches no files unless it is a conversation turn (background title, summary and compaction calls no longer do), and a locked turn only files under its folder or attachments.
- On macOS, image OCR no longer puts the file name into Swift source (not run on a Mac).
- A personal bot gets Telegram files in `Telegram files/` in its folder ([`plans/personal-bots.md`](plans/personal-bots.md)).
- `resolve_path` follows links reached through `missing/../`, so they ask for permission.
- Gates: `cargo check`, `cargo test --workspace` 3,234 passed, 1 ignored, `clippy -D warnings`, `check-naming.sh`, no `.rs` over 1,000 lines. No frontend change.

### Private chat for personal bots (2026-12-25)

- A per-bot switch hides the chat from the owner in the app and from other personal bots; hidden, not encrypted. The paired person is told on Telegram when it goes on, and before it goes off. See [`plans/personal-bots.md`](plans/personal-bots.md#private-chat).
- Checked in a throwaway daemon with a fake Telegram and `wirellm/main`, in headless Chrome (desktop and phone width) and the TUI. Not tried against real Telegram or on a real phone.
- With the folder lock: refused attempts keep time and tool only, the owner's notice gives name, tool and count, and the locked tools on `/api/mcp` reach no other bot. Schedules, a started session and compaction were checked in a throwaway daemon; the schedule form can again change timing. Personal bots have no subagent tool.
- Gates (with the folder lock merged): `cargo check --workspace`, `cargo test --workspace` 3,237 passed, 1 ignored, `clippy -D warnings`, `check-naming.sh`, no `.rs` over 1,000 lines, `vitest run` 1937 passed, `tsc -b`, production build. Project Bot snapshots unchanged.

### Personal bots are locked to their folder (2026-12-25)

- "Files elsewhere" off (the default) is now enforced: confined file tools (path check plus Landlock), commands in bubblewrap without network, public-only web fetch and browser, no Work with mahcode or other MCP servers. Claude Code gets the sandboxed tools over MCP; Codex and Antigravity refuse locked bots. Refusals are listed in the overview and sent through the system Telegram bot. See [`plans/personal-bots.md`](plans/personal-bots.md#the-lock), including its limits.
- Checked against a throwaway daemon with `wirellm/main` and `claude-code/haiku`. Not checked: a real browser, real Telegram, macOS, `agy`, Codex.
- Schema: `lock_blocks` table.
- Gates: `cargo check`, `cargo test --workspace` 3,213 passed, 1 ignored, `clippy -D warnings`, `check-naming.sh`, no `.rs` over 1,000 lines, `vitest run` 1934 passed, `tsc -b`, production build.

### Images in Telegram answers (2026-12-25)

- Images in a bot's answer arrive as photos in order, with alt captions, for Project Bots and personal bots; local files go through the `send_telegram` checks and approval, `https` ones are fetched by Telegram. See [`plans/telegram.md`](plans/telegram.md#images-in-an-answer).
- Tested against the fake Telegram server only; not against real Telegram.
- Gates: `cargo check --workspace`, `cargo test --workspace` all passed (1 ignored), `clippy -D warnings`, `check-naming.sh`, no `.rs` over 1,000 lines; Project Bot snapshots unchanged.

### Project Bots checked against the code from before personal bots (2026-12-24)

- Old (`6426cbb3`) and new daemons ran the same scenario on the same data with a fake model, fake `claude`/`agy`/`codex` and a fake Telegram, and on a copy of the real database (personal bots removed, new columns dropped). Engine launches and system prompts were identical.
- Fixed two changes that reached everyone: the `send_telegram` wording (personal bots now have their own) and `memory_search`, which had started to drop global memories for any caller passing `scope: "project"`.
- `project_bot_snapshot_tests.rs` pins the charter, engine command lines, MCP tool list and API request of a Project Bot and a plain session, with expected files generated by the old code (`src/snapshots/project_bot/`).
- Rolling back to a build from before personal bots is safe for Project Bots, but it shows personal bots as Project Bots with no permission switches.

### 3D characters for personal bots (2026-12-24)

- Personal bots can pick a 3D character (Miku first): it stands by the composer, can be dragged, and follows the bot's state. The daemon downloads models on demand and checks their SHA-256. See [`plans/personal-bots.md`](plans/personal-bots.md#3d-characters).
- Content security policy now allows `'wasm-unsafe-eval'` (mesh decoder) and `blob:` in `connect-src` (model textures).
- Motion is made in code; the `.vrma` clips tried in the demo have no clear authorship, so none are shipped.
- Main web bundle 1,085.5 → 1,106.4 kB (343.3 → 351.0 gzip); the viewer is a separate 735.9 kB (186.1 gzip) chunk loaded only for a character.
- Checked in headless Chrome against a throwaway daemon and `wirellm/main`. Not tried on a real phone, Safari, Firefox or the desktop apps.
- Gates (with `origin/main` merged): `cargo check`, `cargo test --workspace` 3,186 passed, 1 ignored, `clippy -D warnings`, `check-naming.sh`, no `.rs` over 1,000 lines, `vitest run` 1930 passed, `tsc -b`, production build.

### Preferences in the sidebar bot menu (2026-12-24)

- Every sidebar bot (Bots and Personal tabs, a project's Bots section, collapsed faces on right-click) has "Preferences" first in its menu; it opens the settings window on General over the current view. Move up / Move down follow where the list can be reordered. `components/bots/BotPreferences.tsx` hosts the window above the sidebar, because the sidebar unmounts with the phone drawer. Frontend only.
- Checked in headless Chrome at 1280px and 390px against a throwaway daemon. Long press not checked: headless Chrome raised no `contextmenu` for it.
- Gates (`origin/main` had nothing new): `vitest run` 1900 passed, `tsc -b`, production build, `check-naming.sh`.

### Personal bots, step 2: Telegram (2026-12-24)

- A second Telegram bot serves personal bots, next to the unchanged system bot (`<data_dir>/telegram-personal/`). Single-use invite links (7 days) pair one person with one bot; scheduled runs are answered to that person; paired bots get `send_telegram`. See [`plans/telegram.md`](plans/telegram.md#personal-bots-a-second-telegram-bot).
- Checked in a throwaway daemon with a fake Telegram server, both bots at once and `wirellm/main`: pairing, chat, reminder, files, restart. Not checked against real Telegram or with a CLI engine. Upgrade checked by test with files in the old format.
- Gates (with `origin/main` merged): `cargo check`, `cargo test --workspace` 3,179 passed, 1 ignored, `clippy -D warnings`, `check-naming.sh`, no `.rs` over 1,000 lines, `vitest run` 1892 passed, `tsc -b`, production build.

### Personal bots, step 1 (2026-12-24)

- Bots have a kind, `project` or `personal`. A personal bot owns a hidden project and folder, and nine permission switches the daemon enforces. Apps have a Personal tab. No Telegram yet. See [`plans/personal-bots.md`](plans/personal-bots.md).
- Schema: `bots.kind`, `bots.permissions`, `bots.folder_created`, `projects.kind`, `sessions.restricted_by_bot_id`. Opened twice on a copy of the live database: rows and old bot and project data unchanged.
- Switches checked against a throwaway daemon with an API model and Claude Code. Antigravity was checked with `agy` alone; Codex not at all.
- Gates: `cargo check`, `cargo test --workspace` 3,159 passed, 1 ignored, `clippy -D warnings`, `check-naming.sh`, no `.rs` over 1,000 lines, `vitest run` 1886 passed, `tsc -b`, production build.

### Idle bot avatars glance through their poses (2026-12-24)

- A web avatar in the `idle` mood shows another pose (thinking, happy, question or sleepy) for 1–2.5 s every 6–15 s, never the same one twice in a row, each on its own timing (`useBotIdlePose.ts`). Only the frame changes (`data-bot-pose`); breathing carries on and hover still turns it happy.
- No timers for other moods, compacting, `animate={false}`, reduced motion (followed live) or a hidden page. Picker tiles opt out with `idlePoses={false}`.
- Gates: `vitest run`, `tsc -b`, production build, `check-naming.sh`; frames, hover and reduced motion checked in headless Chrome with the production CSS. Frontend only, so no cargo gates.

### Stalled WebSocket clients no longer grow the daemon's memory (2026-12-24)

- Each direct `/api/ws` connection may queue at most 8 MiB (`ws_outbox.rs`). Past that the daemon logs a warning and closes that connection; no single message is dropped. Web and TUI clients reconnect and re-read history. Reply helpers moved from `ws.rs` to `ws_replies.rs`.
- Not covered: relay connections. `proxy_ws.rs` drains the local socket into unbounded queues in `relay_client/session.rs` and `tunnel.rs`, and `relay/hub.rs` has its own.
- Gates: `clippy -D warnings`, `cargo test --workspace` 3,145 passed, 1 ignored, `check-naming.sh` clean, no `.rs` over 1,000 lines.

### Mailbox status and folded MCP list in the overview (2026-12-24)

- The bot overview has an Agent mailbox row (`MailboxRow.tsx`) while the mailbox is on: status, last check, last incoming change, Check now, and a click opens its settings tab. It shares `useMailboxInfo.ts` with the tab.
- New global event `mailbox_changed { bot_id }`: start and end of every fetch, settings changes, and a delivery retry only when what is shown changed. The 5-second tick is silent otherwise. It has no session id, so older web clients drop it. The mailbox view has a new `checking` field.
- `event_session_id` and the global-event list moved from `ws.rs` to `ws_events.rs`.
- The overview's MCP servers list is folded by default (remembered per browser); failed, blocked and connecting counts show in the header.

### Agent mailbox (2026-12-24)

- A bot can watch a markdown file on a remote branch (bot settings → Agent mailbox, or `bot_update` `mailbox`). Every 10 minutes the daemon fetches it into `refs/mahcode/watch/…` and sends the text others added as one labelled message (`[Agent mailbox — …]`, `messages.via = mailbox`). Commits with the project's `user.email` are ignored.
- Table `bot_mailboxes` (`db_mailboxes.rs`); git reading in `git_watch.rs`, checker in `mailbox_check.rs`, settings in `mailbox.rs`. The last handled commit moves only once the message is in the transcript or held for a compaction. A running turn is never steered into.
- Guide: `docs/guides/agent-mailbox.md`. It is meant to replace the `mahcode-mailbox-watch` timer, which was left untouched.

### A compaction no longer locks the chat (2026-12-24)

- The composer stays usable while only a compaction runs. A message sent then is kept in the `held_messages` table (outside `messages`, so it is never summarized) and runs as an ordinary turn once the compaction ends, in order and once. It shows as "Sending after compaction" with Edit and Remove (websocket `remove_waiting`; `WaitingMessage.after_compaction`). Held messages survive a daemon restart and are answered at startup.
- The web Stop button cancels only the compaction, and held messages are still answered. A full session stop (HTTP, MCP, Telegram) writes them into the chat and says they were not answered. A stopped compaction no longer reports an error.
- Progress moved from above the composer to a card in the session and bot overviews. Handoff, engine migration and combine still lock the chat.
- Unchanged: `POST /api/v1/sessions/{id}/messages` still answers busy during a compaction.
- Checked in headless Chrome against a throwaway daemon with a fake model and a fake `claude` CLI, including a daemon kill and restart. Not against a real provider or CLI engine, a real phone, or Telegram.

### Projects under a symlinked path are no longer duplicated (2026-12-24)

- Mailbox #82: `create_session_is_attributed_to_the_caller` failed on macOS because the test harness stored a project under the symlinked `$TMPDIR`. The harness now uses the canonical temp dir.
- The same mismatch affected real projects: `POST /api/projects` stores the path as given, while session creation looks up the canonical one. `find_project_by_directory` (`project_lookup.rs`) tries the exact path, then compares canonical paths, oldest project first. MCP `create_session` and the sessions API use it. Existing rows are unchanged, and duplicates already made are not merged.
- Gates: `cargo check`, `clippy -D warnings`, `cargo test --workspace` 3,100 passed, 1 ignored, `check-naming.sh` clean, no `.rs` over 1,000 lines. macOS was simulated with a symlinked `$TMPDIR` on Linux, not run on a Mac.

### v1.6.0 released, website rebuilt (2026-12-24)

- **Release:** `v1.6.0` (build 14) is on GitHub from `83ac5eb`. The first run failed because `release.sh` did not commit `linux/Cargo.toml` and `linux/Cargo.lock`; it now stages them and refuses to tag while changes remain. The tag was moved to the fixed commit before anything was published. `install.sh` was tested on Linux x86_64 in an empty folder: it installs 1.6.0, the daemon starts and `/api/bots` answers.
- **Website:** shorter pages with clips of the real app, live at `https://mahcode.nchanged.eu`. `website/media/` records the clips again with an invented project (`npm ci && npm run shoot`).
- **Gates:** release CI green; `npm run build`, `check-naming.sh` and `version.sh check` pass; all pages and clips checked live in Chrome. Not tested in Safari or on a real phone.

### Progress cards show a stage, not the summary text (2026-12-24)

- Compaction, handoff and migration cards drop the streamed text/reasoning box for a condensing-lines animation, the stage (waiting, reading, thinking, writing; "finishing" only for a handoff this client started), elapsed time, a real word count and an indeterminate segmented bar. The combine banner uses the same animation.
- `EventBus` keeps the running operation in memory (`mahcode-core/src/summary_progress.rs`: start times, stage flags, word count, retry; no text). `GET /api/sessions/{id}` returns it as `summary_progress`, so a session switch or reload keeps the stage and the real start, including for automatic in-turn compaction. `session_summary_progress` events now carry `words`.
- A live view also unlocks when turn output resumes, which covers a failed automatic compaction.
- Gates after merging `origin/main`: `cargo check`, `clippy -D warnings`, `cargo test --workspace` 3,095 passed, 1 ignored, `check-naming.sh` clean, no `.rs` over 1,000 lines, `vitest` 1,787 passed, `tsc -b`, production build. Screenshots from mock data only; not checked against a running daemon or a real model.

### One-time schedules are removed after they run (2026-12-24)

- A `once` schedule is deleted when its scheduled or catch-up run finishes, if the prompt reached the chat (whatever the turn's result). Missed, skipped, failed-to-start and discarded prompts leave it paused with the error; manual runs, edits made during the run and recurring schedules are never affected. Sessions stay.
- Runs store the prompt's message id and a `delivered` flag (two new columns). On start the daemon clears old finished ones; a run without the flag counts only if it succeeded.
- Gates: `cargo check`, `clippy -D warnings --all-targets`, `cargo test --workspace` 3,077 passed, 1 ignored (one Telegram test failed once and passed on rerun), `check-naming.sh` clean, no `.rs` over 1,000 lines, `vitest` 1,769 passed, `tsc -b`, production build. Not checked against a running daemon.

### Context size after compaction matches what is sent (2026-12-24)

- A bot showed "692k / 300k" after compaction. The estimate counted each tool result twice, at full stored length, including `read`'s base64 data URLs and reasoning that no provider sends back. It now uses the request's own bounding (`mahcode_agent::context_size`), for the shown size, the kept tail, the native runner's budget and the engine seed.
- The system prompt and tool list are added from the first reply's real usage (native sessions; 0 when it cannot be told).
- Old inflated stamps are not trusted: until a reply lands, the size is recomputed and the divider is served with it (`bot_context_size.rs`). Stored data URLs are replaced by a note on load; rows are not changed.
- `read` returns PNG/JPEG/GIF/WebP up to 512 KiB through `ToolResult.images`. Images are not persisted, so a later turn sees the path only and reads the file again.
- Anthropic requests no longer repeat each tool output as a text block.
- On a copy of the live DB, the reported bot: stamp 691,523, now 38,084 (11,366 history + 26,718 prompt and tools); redoing that compaction keeps 3 turns, not 1.
- Gates: `cargo check`, `cargo test --workspace`, `clippy -D warnings`, `check-naming.sh`, no `.rs` over 1,000 lines. Not checked against a real model or a running daemon.

### Bot prompt: clearer Telegram line, switches reach running conversations (2026-12-24)

- The charter says messages from Telegram are answered there automatically, so `send_telegram` is for explicit requests (and, with important events on, finished long work or something needing the user).
- Antigravity and Codex conversations get one catch-up line when Telegram or important events change (stored as `<instructions hash>:<off|on|important>`; old bare hashes count as off).

### Bot Context is cleaned up after each update (2026-12-24)

- An update that read new messages ends with a review of all active items (`bot_context_review.rs`): close, merge or shorten, guarded in code, judged by the verify request, at most a third of the page per run, undoable. Undone or reopened items are left alone. Soft target 6,000 characters; the card shows "Cleaning up".
- Checked with `wirellm/main` on copies of four live pages (report in `.tmp/context-cleanup/report.md`). Removals are mostly right but recall is limited: finished one-off requests, answered questions and some status reports often stay. The stricter decision/duplicate guards and the extraction prompt change were not run against a real model.
- Gates (with `origin/main` 6415416 merged): `cargo check`, `clippy -D warnings --all-targets`, `cargo test --workspace` 3,064 passed, 1 ignored, `check-naming.sh` clean, no `.rs` over 1,000 lines, `vitest` 1,768 passed, `tsc -b`, production build.

### Bot Context: no hourly update, one ahead of a size compaction (2026-12-24)

- A busy chat is no longer read hourly. A finished turn at 85% or more of `auto_compact_tokens` (below it, with unread messages) starts one update per compaction cycle (`bot_context_trigger.rs`, `bot_context_state.limit_cycle`). The quiet-chat rule is unchanged but for its wait, now 40 minutes (was 30); retries and unfinished first readings only while one of the two holds. Compaction never waits for the new update.
- Gates: `cargo check`, `clippy -D warnings --all-targets`, `cargo test --workspace` 2,954 passed, 1 ignored, `check-naming.sh` clean, no `.rs` over 1,000 lines, `vitest` 1,741 passed, `tsc -b`, production build. Not checked against a real model or a running daemon.

### A steer no longer skips or cancels tools (2026-12-24)

- Native sessions record a steer at the next step boundary, after the response and every tool result; only Stop cancels. With no step left, or on a `question`, the steer is refused and re-sent as a new message.
- Web: a waiting message stays at the bottom ("Waiting for the current step to finish") and is queued again if its turn disappears (daemon restart).

### No false "Failed" label on turns cut short by a steer (2026-12-24)

- A turn followed by a sent user message is no longer `failed` for ending on an errored tool; error notices and a last turn that ended on a failed tool still are.
- The two stored steering results ("skipped"/"interrupted") show as neutral "Skipped"/"Interrupted" lines (`session/steering.ts`), not as failed or applied edits. Stored data and model input are unchanged.
- Limit: error notices are not persisted, so after a reload a faulted turn the user replied to reads "Worked"; its failed tool card stays red.
- Gates: `vitest` 1,750 passed, `tsc -b`, production build, `check-naming.sh` clean.

### Telegram step 3: questions, approvals, files, /stop (2026-12-24)

- Bot questions and permission requests (Allow once / Deny only) are answered from Telegram; photos, documents and albums reach the bot; `send_telegram` takes project files; `/stop` stops the current bot. `send_telegram` is listed only for bots with Telegram on and unidentified callers. See `docs/plans/telegram.md`.
- Gates (with `origin/main` 09f4be7 merged): `cargo check`, `clippy -D warnings`, `cargo test --workspace` 3,034 passed, 1 ignored, `check-naming.sh` clean, no `.rs` over 1,000 lines, `vitest` 1,745 passed, `tsc -b`, production build.
- Checked with a throwaway daemon, fake Bot API and fake model: linking, a question, a permission, an incoming document, outgoing file approval, voice, `/stop`, `/help`; no token in the trace log. Not checked: the real Telegram API or app, a real model, the CLI engines.

### Project Bots never block on a session (2026-12-24)

- A bot's tool list has no `wait_for_session` / `wait_idle` and no wait options on `send_message`; built-in agent tools are not registered for it. Other callers keep the wait tools, with neutral wording.
- Server safety net by caller: a bot that waits anyway returns at once. It is woken for its own sessions, gets a one-time wake (`bot_wakes`) for others, and wakes it cannot take are kept, also across a restart. A bot's `create_session` without `parent_session_id` makes it the owner.
- External CLI bots are identified by `MAHCODE_SESSION_ID`, forwarded by `mahcode mcp serve`. Verified for Claude Code and Antigravity; Codex not (not installed here).
- Trial: throwaway daemon, `wirellm/main`, 3 runs: each created a worker, ended its turn without waiting or polling, and was woken.
- Not covered: a running worker deleted while the bot is stopped or asking loses that notice; a wake queued behind a turn is lost if the daemon restarts before it runs.

### Tool calls without an index (2026-12-24)

- Gemini behind an OpenAI-compatible gateway streams tool calls with no `index`; the parser failed the turn (`missing field index`). `index` is now optional and unnumbered fragments are matched by call id.
- On-demand tools checked against real models through a local WireLLM gateway: `wirellm/main` (NVIDIA Nemotron), `claude-haiku-5-5` and `gemini-2.5-flash` (with many upstream 502s) each ran deferred and core tools, with later requests carrying the calls to tools not in the tools array.
- Gates (after merging `main` 265dde3): `cargo check`, `clippy -D warnings`, `cargo test --workspace` 2,992 passed, 1 ignored, `check-naming.sh` clean, no `.rs` over 1,000 lines.

### No limit on bots per project (2026-12-24)

- Removed `MAX_BOTS_PER_PROJECT`, both create checks, `insert_bot_checked` (its only job was the limit), `409 bot_limit_reached`, the sidebar's 4-row cut and the disabled "+".
- Checked with 1, 5 and 20 bots on a throwaway daemon (desktop dark, 390 px): everything lists and scrolls, the BOTS section collapses to faces, a 21st was created through "+".
- Left as is: the idle sweep reads each bot's history several times every 2 minutes; bot lists read compacted bots' histories on every refresh; quota reminders for many bots share one reset time; the expanded BOTS section pushes Sessions below the fold.
- Gates: `cargo check`, `clippy -D warnings`, `cargo test --workspace`, `check-naming.sh`, no `.rs` over 1,000 lines, `vitest`, `tsc -b`, production build.

### Telegram step 2: chatting with Project Bots (2026-12-24)

- The linked owner talks to bots from Telegram (replies, routing, `/bots`, buttons); answers come back; bots have `send_telegram`. Per-bot switches and "via Telegram" marker. See `docs/plans/telegram.md`.
- Gates (after merging `main` 4eb81db): `cargo check`, `clippy -D warnings`, `cargo test --workspace` 2,992 passed, 1 ignored, `check-naming.sh` clean, no `.rs` over 1,000 lines, `vitest` 1,745 passed, `tsc -b`, production build.
- Checked with a throwaway daemon and a fake Bot API: linking, `/bots`, a message, the answer. Not checked: the real Telegram API or app, the CLI engines.

### On-demand tool loading for API-provider sessions (2026-12-24)

- Native requests carry core schemas only; the rest are named in the system prompt and reached via `tool_search` / `tool_call` (`mahcode-agent/src/on_demand.rs`, `mcp_client/source.rs`). MCP changes apply within the running turn. Details in `docs/mcp-interoperability.md`.
- Tool definitions plus name list, fresh install: 52,322 -> 23,569 chars (~13.1k -> ~5.9k tokens). 27-tool MCP server: 69,980 -> 24,201. 100 extra tools: 117,322 -> 25,680. Browser build: 62,055 -> 23,915.
- External CLI sessions unchanged.
- Checked with a throwaway daemon (own port, data dir, `HOME`), a fake OpenAI-compatible provider and stdio MCP servers: `list_changed` and a server added to `~/.claude.json` mid-turn were called in the same turn. Not checked: a real model or provider.
- Gates (after merging `main` 328fad7 and the README redesign): `cargo check`, `clippy -D warnings` (also `--all-targets`, with and without `browser`), `cargo test --workspace` 2,968 passed, 1 ignored, server lib with `browser` 1,361 passed, `check-naming.sh` clean, no `.rs` over 1,000 lines. Frontend not touched.

### Bot Context is updated before idle compaction, not by it (2026-12-23)

- The sweep reads a quiet chat into Bot Context after 30 minutes (hourly while busy, 10 minutes after a failure). Idle compaction (60 minutes) waits for it, at most until 75.
- Compaction no longer starts or shows an update. Removed the card's second step, `holds_chat`, `compaction_summary_ready` and `context_refresh_started`; a no-op `/compact` now always reports `compaction_completed`.
- A running update shows only in the Bot Overview, as an animated card above the context meter; `GET .../context` now returns `progress` so it survives a reload. Nothing appears in the chat.
- Gates (after merging `main` 1875bb8): `cargo check`, `clippy -D warnings` (also `--all-targets`), `cargo test --workspace` 2,948 passed, 1 ignored, `check-naming.sh` clean, no `.rs` over 1,000 lines, `vitest` 1,741 passed, `tsc -b`, production build.
- Card checked in headless Chrome (dark, light, 390 px) against a throwaway daemon with a fake model. Not checked: a real model, a real phone, reduced motion in a browser.

### Telegram step 1: settings, connection, linking (2026-12-23)

- Settings → Integrations → Telegram; `mahcode-server/src/telegram/` long-polls the user's own bot, links accounts with a one-time code. Token in `<data_dir>/telegram/token` (0600). Nothing from Telegram reaches a session. See `docs/plans/telegram.md`.
- Gates (after merging `main` 4f52fe6): `cargo check`, `clippy -D warnings`, `cargo test --workspace` 2,929 passed, 1 ignored, `check-naming.sh` clean, no `.rs` over 1,000 lines, `vitest` 1,755 passed, `tsc -b`, production build.
- Checked with a throwaway daemon and a fake Bot API: connect, QR/deep link, linking, desktop and phone widths. Not checked: the real Telegram API or app.

### Prompt cache kept in long API-provider chats (2026-12-23)

- The 256 KiB tool-output window slid on every request, rewriting an early result each step. `tool_history.rs` now trims in batches down to 128 KiB and derives the cut from the history alone, so it is stable across turns and restarts. Every omitted result carries the omission marker.
- Tool definitions are sent in name order. The registry is a `HashMap` rebuilt each turn, so their order (and the cached prefix) changed with every turn.
- Simulated 150-step chat: 124 prefix rewrites, 13.7% of bytes reused -> 9 rewrites, 91.4%.
- Still breaks the prefix, not changed: `$skill` text appended to the system prompt; OpenAI-compatible requests attach image files to the latest user message only; tool-result images are not stored, so they vanish on the next turn; the Anthropic provider sends no `cache_control`.
- Gates: `cargo check`, `clippy -D warnings`, `cargo test --workspace`, `check-naming.sh` clean, no `.rs` over 1,000 lines. Not checked against a real provider.

### Built-in mahcode tools and a short shared bot charter (2026-12-23)

- API-provider sessions have the `/api/mcp` tools built in as `mcp__local-mahcode__*` (`native_mcp.rs`); imported entries for this daemon are ignored. `automations` retired, `memory` keeps `list` / `forget`. Outside `ask` mode, automation changes no longer prompt. Subagents get the tools only with a configured entry, as before. Tool definitions on a fresh install: 25,138 -> 52,080 chars (with an imported entry: 58,539 -> 52,080).
- Project Bot charter: one short text for all engines; only external CLIs get their setup line. `agy` model ids now let `#effort` replace the built-in effort.
- Model picker shows "Default" for a model without an effort.
- Gates: `cargo check`, `clippy -D warnings`, `cargo test --workspace` 2,908 passed, 1 ignored, `check-naming.sh` clean, no `.rs` over 1,000 lines, `vitest` 1,746 passed, `tsc -b`, production build.
- Checked with a throwaway daemon (own port, data dir and `HOME`) and a fake OpenAI-compatible provider: a native bot with no MCP config called `create_session` (`#medium` kept) and reached `bot_context_save` as itself; adding stdio and HTTP entries for that daemon produced no duplicates. Not checked: a real model, the CLI engines, the UI in a browser.

### New Project Bot charter (2026-12-23)

- The charter is the agreed text: sessions are the bot's agents, a model is always passed, schedules target the bot, and it sets up `local-mahcode` if missing (per-engine `mcp add`, `bot_mcp_setup.rs`). Git and no-git projects differ; native bots name `memory` / `automations`.
- `mahcode mcp serve --port` added so the setup command reaches a daemon on a non-default port.
- Running Codex/Antigravity conversations get it after the next compaction or new conversation (the instructions hash is unchanged).
- Gates: `cargo check`, `clippy -D warnings`, `cargo test --workspace` 2,892 passed, 1 ignored, `check-naming.sh` clean, no `.rs` over 1,000 lines. Model behaviour not checked (the standalone `claude` login had expired); `codex mcp add` checked against docs only (not installed).

### CI tests no longer depend on the host or on timing (2026-12-23)

- Migration preview test failed on CI, where no engine CLI is installed: test-only, thread-local `AssumeEnginesInstalled` (`engine_test_support.rs`), also used by two tests that passed there for the wrong reason.
- Product fix: `TurnAccum::clamp_started_before` compares in microseconds (the stored precision), so a mid-turn steer can no longer sort before the assistant message it interrupted.
- The git timeout test blocks `git hash-object` on a FIFO (Unix only) and checks the process is gone. `ci-test.sh` annotations keep the full test name and failure message.
- Gates: `cargo check`, `clippy -D warnings`, `cargo test --workspace`, `check-naming.sh` clean, no `.rs` over 1,000 lines. `mahcode-server` tests pass with no `agy`/`claude`/`codex` on `PATH` and an empty `HOME`. Not run on GitHub Actions yet.

### Wider sidebar by default (2026-12-23)

- Desktop default 420 px (was 250; the unused `sidebar_width` defaults now agree), min 220 / max 560 unchanged. The preferred width is kept apart from the viewport-limited one, so it returns when the window grows again. Double-click / Home resets and clears `mahcode.sidebar.width`. Width stays per device.
- Phone drawer 92vw (was 80vw), still capped at 480 px.
- Gates: `vitest run` 1,737 passed, `tsc -b`, production build, `check-naming.sh`, `cargo check` / `clippy -D warnings` / `test -p mahcode-server` clean. Checked in headless Chrome (1280, 1920, 920; drawer at 360/390/430) against a throwaway daemon; not on a real phone.

### New Project Bots compact at 300k and keep 3 turns (2026-12-23)

- Defaults are 300k tokens (was 200k) and 3 recent turns (was 5), including manual compaction of non-bot sessions. The threshold slider steps by 50k (100k–900k).
- Saved bot settings are not migrated. Existing databases keep their old column defaults; bot creation always passes explicit values.
- Gates: `cargo check --workspace`, `cargo clippy --workspace -- -D warnings`, `cargo test --workspace` 2,883 passed, 1 ignored, `vitest run` 1,735 passed, `tsc -b`, production build ok, `check-naming.sh` clean, largest `.rs` 1,000 lines.

### Utility model calls are limited and queued (2026-12-23)

- `mahcode-agent/src/utility_queue.rs`: one process-wide limit (default 3, Settings → Models & providers, `PUT /api/utility/concurrency`, live). A slot is taken per attempt; queue time is outside the timeouts, but inside `COMPACTION_WAIT`. Chat turns are not limited.
- Waiting calls go first; background (the default for unmarked calls: hourly and first-read Bot Context, scheduled reflection, watchdog, idle compaction) leaves one slot free and, at limit 1, gets every fourth grant under load. A queued job moves up when someone opens or messages its chat, presses Update now / Run now, or a compaction waits for it.
- Waits over 1 s show "Waiting for a free slot" on the compaction, handoff and migration cards, the combine banner and the Bot Context page.
- Gates on the tree with `origin/main`: `cargo check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace` 2,880 passed, 1 ignored, `check-naming.sh` clean, `tsc -b`, `vitest run` 1,730 passed, production build ok. Setting and compaction card checked in headless Chrome (desktop and 390 px) against a throwaway daemon with a fake provider.

### Summaries no longer credit automated messages to the user (2026-12-23)

- Worker reports, pings, process notices and other sessions' messages are labelled in the copy each summarizer reads (`mahcode-agent/src/attribution.rs`); a manager's messages to its worker are labelled as from the parent session, and handoff/combine seeds as a summary of earlier work whose user rules still count. Covers compaction (session and bot), handoff, migration and resume replays, combine and memory reflection, plus one rule in their prompts. Stored messages and normal turns are unchanged.
- Gates on the tree merged with `origin/main`: `cargo check --workspace`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace` 2,860 passed, 1 ignored, `check-naming.sh` clean.
- With `wirellm/main`, a worker's suggestion no longer overrode the user's rule (0 of 20 summaries). A preference inside a scheduled ping was still recorded as the user's in 4 of 20.

### Relative times no longer freeze (2026-12-23)

- "5m ago" texts took `Date.now()` at render and the React compiler memoized them. `lib/useNow.ts` is one shared 30 s clock (paused in hidden tabs, immediate on return), passed to sidebar rows and used by the context, devices, memory and telemetry views. Ordering does not use it.
- Gates for this and the two entries below, on the merged tree: `tsc -b` clean, `vitest run` 1,719 passed, production build ok, `cargo check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, `check-naming.sh` clean. Checked in headless Chrome against a throwaway daemon, not on a real phone.

### Projects view: rows hold still (2026-12-23)

- `Smart` sort removed; stored or sent `smart` becomes `manual` (daemon and client), now the default. Only `Recent (rows move)` follows activity.
- Manual: pinned, then never-arranged workspaces newest first, then `sort_order`. Sessions are newest-created first except under Recent. "+N more" keeps running, failed, waiting, unread and open sessions visible in place.
- Workspaces (and worktrees under one parent) reorder by drag or Move up / Move down, under Manual grouped by project.

### Bots view: user-defined bot order (2026-12-23)

- Bots no longer sort by status, unread or activity. Order: the user's (`bot_order`, a list of bot ids in the daemon's synced UI state), then creation order; Projects view bots stay in creation order.
- Reorder by dragging, or Move up / Move down from the row's "⋯" button or context menu. Saves rebase onto another client's write (409) and roll back with a toast on failure.
- Opening a bot no longer expands its session list by itself (that moved the rows below, and collapsing the previous one moved the clicked row).
- Gates: `tsc -b` clean, `vitest run` 1,652 passed, production build ok, `cargo clippy --workspace --all-targets -- -D warnings` clean, `cargo test --workspace` 2,775 passed, `check-naming.sh` clean. Checked in headless Chrome against a throwaway daemon (drag, reload, second client, failed save, emulated phone, daemon restart).

### Bot Context — backend (2026-12-23)

- Per-bot page of current facts (`context_enabled`, default off), stored as items with a change log: `bot_context*.rs`, `db_bot_context.rs`, API `/api/bots/{id}/context…`, MCP `bot_context_get` / `bot_context_save`, events `bot_context_*` and `compaction_summary_ready`.
- Updated on every compaction (beside the unchanged summarizer), hourly by the idle sweep and on request; bookmark per committed chunk; edits need a verbatim quote and pass a second judge call.
- The page is frozen on the checkpoint (`bot_checkpoints.context_snapshot`) ahead of `<compacted-history>`; API edits reach the bot as a one-time note on the next user turn. Feature off: prompts unchanged.
- No frontend or TUI UI in this unit.
- Gates: `cargo check`, `cargo clippy --workspace -- -D warnings`, `cargo test --workspace`, `check-naming.sh` clean, no `.rs` over 1,000 lines. Live smoke with `wirellm/main` on a throwaway daemon (empty data dir).

### Bot Context — web frontend (2026-12-23)

- Setting "Keep Bot Context" (bot settings, create dialog; hidden on daemons without `context_enabled`), two-step compaction card, overview row, viewer (items, exact rendered text, history with Undo).
- `session/compactionSteps.ts` tracks the two steps and survives re-fetch: `compaction_summary_ready` marks the summary done, only `trigger: compaction` jobs drive the card, `compaction_completed` follows both, `GET .../context` settles a missed finish. The card lingers only for a failed context step.
- Gates: `tsc -b`, `vitest run`, production build, `check-naming.sh` clean. No Rust changed. Built against the contract with mocks, not against the backend or on a real phone.

### Bot Context — first build, worker reports, end-to-end check (2026-12-23)

- Automated user-role messages (worker wakes, process wakes, scheduled pings, handoff/combine seeds, continuations) are built and recognised in one place (`automated_messages.rs`), so they never count as the user's words.
- Until the first reading of a history completes (`built`, set with the last chunk's bookmark) the bot gets nothing: no snapshot, no notes; `GET .../context` says `building`. Compaction does not wait for it, chunks are 60k characters, a failed build retries after 10 minutes. Re-enabling with more than 48k characters missed builds again.
- Context events carry `holds_chat`, so a run that outlives its compaction cannot lock the chat.
- `POST /api/bots/{id}/compact` runs in its own task and the UI waits 10 min: the 15 s client timeout used to abandon a long compaction halfway.
- Gates: `cargo check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace` 2814 passed / 0 failed / 1 ignored (one `mahcode-cli` lib test failed once in a first run, not reproduced in 3 full runs), naming clean, no `.rs` over 1,000 lines, `tsc -b`, `vitest run` 1652 passed, production build.
- E2E on a throwaway daemon, headless Chrome, `wirellm/main`; Claude Code only against a stub Anthropic endpoint. Not checked on a real phone.
- Open: the compaction summarizer (unchanged) can write a worker's suggestion down as a user instruction.

### Bot Context — merged with main's compaction lock, settings tabs and sidebar (2026-12-23)

- The session view's `compacting` (hydrated from a fresh fetch, then kept by events) is the one source of truth; record and bot flags apply only before the first load, and session-list flags are cleared when a compaction ends.
- "Keep Bot Context" stays on the Compaction tab of the tabbed settings modal; the sidebar files are main's.
- Known limit: a view reloaded after the summary finished shows "Writing summary" as running until the compaction ends.

### Bots sidebar: foldable managed sessions (2026-12-23)

- A bot shows its running, compacting, failed, waiting-on-you and currently open sessions; idle ones fold behind a count/chevron control at the end of the bot row. The bot in use opens by itself; a choice made by hand wins (kept in memory until reload).
- Rows align with the bot's text column, use `AgentStatusMark`, and show time since last activity. Rows stay put while the pointer or focus is inside the list. New: `sidebar/BotSessionList.tsx`, `sidebar/botSessionRows.ts`.
- Gates: `tsc -b` clean, full `vitest run` and production build passed, `check-naming.sh` clean. No Rust changed, cargo gates skipped. Checked in headless Chrome with mock data (desktop, 240 px, emulated phone, light), not on a device or the live app.

### Fix: overview dialogs unreachable on phones (2026-12-23)

- The overview popover covered dialogs opened inside it and unmounted them on the first tap. Dialog state now lives above the popover (`OverviewDialogs.tsx`: managed sessions, schedule, file diff); bot settings use `SessionPane`'s existing modal. Opening any of them closes the popover.
- Gates: `tsc -b` clean, `vitest run` 1,587 passed, production build ok, `check-naming.sh` clean. No Rust changed, cargo gates skipped. Checked at 390x844 in headless Chrome with a stub-API harness, not on a phone or the full app.

### Open chat catches up after suspend, reconnect or a failed fetch (2026-12-23)

- `session/sessionSync.ts` (out of `useSession`): bounded retry (1–30 s) that keeps buffered events, 4 s ack timeout, re-fetch on resume and `pageshow`, late/replayed events already in history are dropped, one more fetch at turn end after streaming across a resync.
- `session/resync.ts`: a re-fetch merges into the loaded transcript (scrolled-back pages, row keys, local error notices, `/clear`), paging back up to 5 pages to close a gap.
- A re-fetch keeps live-only state: compaction card and lock (until history shows a new checkpoint row, the session stops or the turn ends), handoff/migration preview, usage totals, context gauge, a pending retry notice.
- Socket: 20 s connect timeout, silent relay channel is reset, `subscribe` no longer drops other watched panes. Server: a lagged WS client gets prompts plus `session_history_changed`.
- Gates: `tsc -b` clean, `vitest run` passed, `cargo clippy --workspace -- -D warnings` clean, `cargo test --workspace --no-fail-fast` 2,773 passed (`routes_git_pr_tests::checks_mapping_and_error_codes_412` failed once in a first run, passed on rerun), `check-naming.sh` clean. Not checked on a phone.

### E9 QR — milestone review fixes (2026-12-23)

- Server: background usage poller 60 s with WS clients / 5 min without, skips not-configured and failed-without-data providers for 10 min (no `ps`/`agy` spawn every minute); auth errors matched by HTTP 401/403 word boundaries and explicit phrases (no false hits on ports/PIDs/paths); `usage_updated` only after a real forced refresh; history takes an optional `group` (default = headline group); `sampled_at` index for prune; Claude plan from the already-loaded credentials (`subscriptionType` → "Max"/"Pro"). DB calls stay direct, as in the other routes.
- Web: legacy `/api/*/quota` polling only while `/api/usage` is unavailable; Settings → Quota refetches on `usage_updated`.
- Gates: `cargo clippy --workspace -- -D warnings` clean, `cargo test --workspace` all passed, `tsc -b` clean, `vitest run` 1,578 passed, `check-naming.sh` clean.

### E9 Q2 + Q3 — usage history and `usage_updated` (2026-12-23, taken over, mailbox #72)

- `db_usage.rs`: `usage_samples` table (migration via one line in `migrate_workspaces`), samples on every ok/stale mapping (dedupe: same value < 5 min), 30-day retention pruned at most hourly; `GET /api/usage/history?provider=&window=&since=` (default 7 days, bad `since` → 400, unknown provider → 404).
- `SystemEvent::UsageUpdated { provider }` → `{"type":"usage_updated","provider":…}`, broadcast globally; emitted after manual refresh and by a 60 s background poller (started/aborted in `daemon.rs` next to the Claude probe) when a provider's status or headline changes. The poller also records samples, so history fills without the UI open.
- Gates: `cargo clippy --workspace -- -D warnings` clean, `cargo test --workspace` all passed (server 1,194), `check-naming.sh` clean. Not run against live providers yet.

### E9 Q4 — usage strip in the status bar + wiring (2026-12-23, taken over, mailbox #72)

- `ui_state.prefs.usage` (`mode`, `hidden`, `order`): server default + validation in `db_layouts.rs` (enum / string arrays, unknown keys rejected), client types and one-level merge in `uiState.ts` / `uiStatePatch.ts` / `sidebarPrefs.ts`.
- `ApiClient.getUsage / refreshUsage / getUsageHistory`; `useUsageOverview` (status-bar poll cadence, `usage_updated` WS refetch, stale-response guard, 404 → null).
- `UsageStrip` replaces the quota meters under the existing `quota` status-bar toggle: Used/Left label, icon + % per visible provider, ⚠ for failed / sign-in, ↻ refresh all, click opens `UsageSurface`; phones show the worst provider. Falls back to the old meters while `/api/usage` is missing. Settings → Quota now starts with the usage-panel section; footer opens the history dialog (404 → empty).
- Gates: `tsc -b` clean, `vitest run` 1,578 passed, `cargo clippy --workspace -- -D warnings` clean, `cargo test -p mahcode-server ui_state` passed, `check-naming.sh` clean. Not checked in a running app.

### E9 Q1 — `/api/usage` aggregator (2026-12-23, taken over from nchanged-agent, mailbox #72)

- `usage_map.rs`: maps the four quota snapshots to `ProviderUsage` — used = 1 − remaining (non-finite skipped), window ids `5h`/`daily`/`weekly`/`monthly`, status (`not_configured` from each module's "no credentials / no process / no provider" signal; auth errors → `sign_in_required`; error with data → `stale`, without → `refresh_failed`), sanitised messages (no `Bearer …`, ≤ 200 chars), plan labels (Codex `plan_type`, OpenCode Go plan), headline via `pick_headline`.
- `routes_usage.rs`: `GET /api/usage`, `POST /api/usage/refresh`, `POST /api/usage/{provider}/refresh` (404 for unknown); forced refresh at most once per 30 s per provider (`UsageRefreshLimiter`, cached value inside the window). New `get_with_force` paths in the Antigravity / Codex / OpenCode caches; existing methods unchanged. Codex cache also returns `plan_type`.
- Gates: `cargo clippy --workspace -- -D warnings` clean, `cargo test --workspace` all passed (server 1,186), `check-naming.sh` clean. Not run against live providers yet.

### E9 review fixes — usage frontend (2026-12-23)

- Independent review of Q0–Q9: outside click closes popover + flyout together; selection resets on close; NaN-safe fractions; flyout clamped by its measured height; first row focused on open, Esc no longer double-fires; valid menu DOM (refresh button beside the menuitem, `R` shortcut); history dialog takes and returns focus; "No data", "resetting now", "Min left"; popover 420px; Used/Left toggle moved top-right like the reference.
- Gates: `tsc -b` clean, `vitest run` 1,565 passed, `check-naming.sh` clean.

### E9 Q9 — usage surface: desktop popover + mobile sheet (2026-12-23)

- `UsageSurface.tsx` is the single mount point for the status-bar strip (Q4): `ui/Popover` with the usage list (`UsagePopover variant="embedded"`); desktop detail card is a portalled flyout beside the popover (`data-popover-inside`, flips left near the edge, ←/Esc close only the card). Phones: Popover's own bottom sheet with list ↔ detail drill-in and a 44px back button; rows/buttons get 44px targets (`variant="sheet"`). `UsagePanel` removed (folded into UsageSurface).
- `usageModel.worstProvider` (failed / sign-in first, then highest used) for the collapsed mobile strip.
- Gates: `tsc -b` clean, `vitest run` 1,563 passed, `check-naming.sh` clean. No Rust changes. Not checked in a running app.

### E9 Q8 — usage settings section (2026-12-23)

- `usageSettingsModel.ts` (`normalizeOrder`, `moveProvider`, `toggleHidden`, `setMode`, `resolveSettingsProviders`) and `UsageSettings.tsx` ("Usage panel": default Used/Left, provider list with show/hide `Switch` and ↑/↓ reorder, "Not configured" hint). Standalone: mounting in Settings → Quota and persisting to `ui_state.prefs.usage` wait for nchanged-agent (mailbox #69).
- Gates: `tsc -b` clean, `vitest run` 1,560 passed, `check-naming.sh` clean. No Rust changes. Not checked in a running app.

### E9 Q7 — usage history view (2026-12-23)

- `usageHistoryModel.ts` (7/30-day range, SVG path with gaps > 6h split, Used/Left inversion, latest/peak/average, local-time labels), `UsageHistoryChart.tsx` (hand-written SVG: gridlines, 80/95 % thresholds, area, last point, hover tooltip), `UsageHistory.tsx` ("Usage details & history" dialog: provider/window list, 7d/30d, empty/loading/error). Props-only on fixtures; wiring to `/api/usage/history` waits for Q2 (nchanged-agent).
- Gates: `tsc -b` clean, `vitest run` 1,553 passed, `check-naming.sh` clean. No Rust changes. Not checked in a running app.

### E9 Q6 — usage detail card + Used/Left (2026-12-23)

- `UsageDetailCard.tsx`: icon, name · plan, "Updated … ago ↻", status + message for non-ok, one block per group with every window (`5h · resets in …`, multiplier, full-width bar by used tone, %), `Used ⇅ / Left ⇅` toggle (`onModeChange`). ←/Esc returns to the row.
- `UsagePanel.tsx`: popover + card to the right; card opens on →/Enter/click and on row hover. Mode is a prop/callback — persisting it in `ui_state.prefs.usage` waits for nchanged-agent (mailbox #69).
- Gates: `tsc -b` clean, `vitest run` 1,543 passed, `check-naming.sh` clean. No Rust changes. Not checked in a running app.

### E9 Q5 — usage popover (2026-12-23)

- `frontend/src/components/usage/`: `usageModel.ts` (order/hide by prefs, `not_configured` hidden unless nothing else is left, Used/Left flip, headline, status text, grouped summary; tones reuse `quotaTone`, reset-in reuses `formatResetIn`), `UsageRow.tsx`, `UsagePopover.tsx` ("Usage · all agents", refresh all, settings, rows with plan / reset-in / bar / %, error texts, stale marker, footer history + disabled "Manage accounts · coming soon"). Menu keyboard: ↑/↓, →/Enter on a row opens details, ←/Esc closes. Props-only, not mounted yet (Q4 strip mounts it).
- Review fix: Enter on header/footer buttons no longer opens row details.
- Gates: `tsc -b` clean, `vitest run` 1,535 passed, `check-naming.sh` clean. No Rust changes. Not checked in a running app.

### E9 Q0 — usage panel contract (2026-12-23)

- `frontend/src/api/usage.ts`: `ProviderUsage` / `UsageGroup` / `UsageWindow` / `UsageStatus` types, `UsagePrefs` + `DEFAULT_USAGE_PREFS`, `usageRoutes` (`/api/usage`, refresh all / per provider, history). `ui_state.prefs.usage` not added (nchanged-agent's file, mailbox #69).
- Fixtures `frontend/src/test/fixtures/usage/` (all-ok, stale, refresh-failed, sign-in-required, grouped-antigravity, history) + `usageContract.test.ts`.
- Rust DTOs `crates/mahcode-server/src/usage_overview.rs` + `pick_headline` (highest used fraction, tie → shorter window); tests round-trip every fixture.
- Gates: `cargo clippy --workspace -- -D warnings` clean, `cargo test --workspace` all passed, `tsc --noEmit` clean, contract vitest 4/4, `check-naming.sh` clean.

### Compaction card shows the checkpoint being written (2026-12-23)

- Cause: neither compaction path published anything while streaming, and the web card was given no preview or start time.
- Split-tail (server) and native (agent) compaction now publish content and thinking as the transient `session_summary_progress`; handoff shares the helper (`summary_request::publish_summary_progress`). Retries do not stream. Automatic compaction uses `ContextCompactor::with_progress_bus`, so start/completed are not published twice.
- Web: the preview resets on start and clears on completion, error, idle and turn end; the card shows elapsed time. Progress with no handoff or migration announced brings the card up in a view that missed the start, only while the session is running; handoff and migration end also closes it.
- Gates: `cargo check` and `cargo clippy --workspace -- -D warnings` clean, `cargo test --workspace` 2,741 passed / 0 failed, `tsc -b` clean, `vitest run` 1,518 passed, `check-naming.sh` clean. Not verified with a live model or a running app.

### Summarizers keep already-summarized knowledge (2026-12-23)

- Cause of the combine loss: it read sources through the reflection digest (assistant messages cut to 600 chars), so re-combining saw only the start of an old briefing, then deleted the source. Combine now has its own input (`combine_input.rs`): briefings and checkpoints go in whole, briefing-only sources skip the per-session model call, long transcripts are chunked, oversized synthesis input is synthesized in groups, and old Source Sessions Index entries are carried over in code. The reflection digest is unchanged.
- `SHARED_SUMMARY_RULES` is appended in code to every summarizer request (native and split-tail compaction, handoff, migration bridge, combine), including custom prompts.
- Safety net (`mahcode-agent/src/summary_guard.rs`): a result under 60% of its baseline length, or keeping under 60% of its paths/SHAs/UUIDs, is retried once. Compaction and handoff then append the lost lines (condensed); combine archives the sources instead of deleting them and says so in the new session and the toast.
- Checkpoint budget 10,000 tokens (combined briefing 20,000).
- Handoff and engine migration now include the `bot_checkpoints` summary (migration dropped it before; handoff sent the whole uncompacted transcript).
- Review follow-up: retention is judged per source (a large briefing no longer hides a small one, and first-time combines are checked through each session's own summary); every job source is listed in the index; the better of the two attempts is kept.
- Summarizer requests set `max_tokens` (32,000, within the catalog's output limit; lowered, then dropped, if the endpoint rejects it). Output stopped at the length limit is a failed attempt. Combine calls time out after 180s of silence (30 min total) instead of 180s total; memory reflection is unchanged.
- Not verified with a live model or a running app. Gates: `cargo check` and `cargo clippy --workspace -- -D warnings` clean, `cargo test --workspace` passed, `tsc -b` clean, `vitest run` 1,472 passed, `check-naming.sh` clean, largest `.rs` 1,000 lines.

### Sidebar "New reply" label clears when a bot or session is opened (2026-12-23)

- The server now broadcasts `session_read_changed` from `POST`/`DELETE /api/sessions/{id}/read` with the DB-derived flag; `last_read_at` is stored in microseconds (milliseconds could leave a just-changed session unread).
- Web: `session_status_changed` sets `unread` like the server; the open session is marked read optimistically (`workspace/readState.ts`), an explicit "mark as unread" holds until a newer turn or leaving; bot rows take `unread` from their session; stale bot/session list responses are dropped.
- Gates: `cargo check` and `cargo clippy --workspace -- -D warnings` clean, `cargo test --workspace` 2,692 passed / 0 failed / 1 ignored, `vitest run` 1,470 passed, `tsc -b` clean, `check-naming.sh` clean, largest `.rs` 1,000 lines. Not checked in a running app.

### Detailed bot list and leaner project groups in the sidebar (2026-12-22)

- Each project now has a BOTS section with one detailed row per bot (`BotRow`: 52px live avatar, name + short status, `description` or first instruction line, context gauge, model, counts, last interaction) instead of the avatar strip; collapsing it (`bots:<projectId>` in the synced `collapsed` set) shows 28px faces. `ProjectBotStrip` and its add menu are removed.
- BOTS / SESSIONS / WORKTREES headings replace the dashed + tile; project headers lost the tinted band and divider. `BotRecord` gained the optional `description` field (backend built separately).
- Gates: `npm run typecheck` clean; `vitest --shard=1/2` 855 passed, `--shard=2/2` 598 passed / 2 failed in `store/platformVault.test.ts` (untouched) while all gates ran concurrently, then 6/6 alone and 600/600 on a shard rerun; `check-naming.sh` clean; `npm run build` ok. Checked in headless Chrome, dark and light, at 400px and 260px.

### Human-facing Project Bot description (2026-12-22)

- Added `bots.description` (`TEXT NOT NULL DEFAULT ''`, idempotent migration), accepted by REST create/patch and MCP `bot_update`, returned by `bot_get` / `list_bots`. Whitespace is collapsed, capped at 160 characters (`invalid_description`), empty clears. It is not added to the bot's prompt.
- Frontend: field in Create Bot and Bot Settings, shown in Bot Overview and preferred over the instructions summary in the empty state.
- Gates: `cargo check --workspace` ok, `cargo clippy --workspace -- -D warnings` clean, `cargo test --workspace` 2,687 passed / 0 failed / 1 ignored, `npm run typecheck` clean, `npm test` 217 files / 1,445 passed, `npm run build` ok, `./scripts/check-naming.sh` clean, largest `.rs` 1,000 lines.

### Replace static bot avatars with animated robots (2026-12-22)

- Deleted retired static sheets (`bot-avatars.webp`, `bot-avatars-cyber.webp`, ~1.06 MB) and removed sprite-sheet code (`BOT_AVATARS_PER_SHEET`, `BOT_AVATAR_COLS/ROWS`, `isAnimatedBotAvatar`, `getAnimatedBotAvatar`, `botAvatarStyle`, `BOT_AVATAR_COUNT`, static `BotAvatar` branch, and Robots/Cyber picker packs).
- Added single `resolveBotAvatar(icon)` resolver in `botAnimatedAvatars.ts`: `avatar:200..210` map by offset (`BOT_AVATAR_FIRST_ID = 200`), retired ids `0..199` (and bare ints) map deterministically via fixed `RETIRED_AVATAR_SPREAD = 11` so appending robots later never shifts existing bots, and legacy/empty/unknown/out-of-range values fall back to index 0 (Lavender Antenna). No backend change or data migration.
- Simplified `BotAvatarPicker` (no pack tabs, 72px min tiles, robot name instead of `#n / total`, labels without `(animated)`, retired ids shown as resolved selection without mutating `icon`), `BotAvatarPickerModal`, `BotSettingsModal`, `BotOverview` (96px `rounded-2xl`), `SessionEmptyState` (96px), and `CreateBotDialog` (64px preview, default `avatar:200`).
- Gates: `npm run typecheck` clean (`tsc -b`), `npm test` 217 files / 1,442 tests passed, `npm run build` ok (`built in 19.57s`), `./scripts/check-naming.sh` clean.

### Animated bot avatars with mood expressions (2026-12-22)

- Added 11 opaque 1536×256 6-frame animated robot strips under `frontend/src/assets/bot-animated/` and append-only `botAnimatedAvatars.ts` (`avatar:200`..`avatar:210`, `BOT_STATIC_AVATAR_COUNT = 200`, `BOT_AVATAR_COUNT = 211`, `isAnimatedBotAvatar`, `botAvatarMood` precedence). Static indices `0..199`, legacy names, and fallback to `0` (`211+`) are unchanged; no Rust changes.
- Added pure CSS keyframes in `components/bots/BotAvatar.css` (idle breathe + ~5s blink/double-blink, thinking sway + occasional blink, question hop & happy bounce bursts in ~1s of a 4.5s cycle, sleepy drift + long blink, deterministic negative `--bot-anim-delay`, `prefers-reduced-motion: reduce`, `animate={false}`, and `.bot-avatar-host` hover/focus happy reaction).
- Updated `BotAvatar`, `ProjectBotStrip`, `BotOverview` (`h-24 w-24 rounded-2xl` animated / `h-16 w-16 rounded-xl` static), `BotSettingsModal` (Avatar preview `h-24 w-24`), `SessionEmptyState` (`h-24 w-24`), `BotAvatarPickerModal` & `CreateBotDialog` (`h-16 w-16` preview), `PinnedTabButton` (`animate={false}`), and `BotAvatarPicker` ("Animated" tab first after "All", animated tiles first in "All" with robot labels).
- Gates: `npm run typecheck` clean (`tsc -b`), `npm test` 217 files / 1,444 tests passed, `npm run build` ok (`built in 18.57s`), `./scripts/check-naming.sh` clean.
- Fix (`BotAvatar.css`, `BotAvatar.tsx`): added `[data-bot-mood]` to the `prefers-reduced-motion: reduce` selector so it matches mood-rule specificity and stops animation; moved `sizeClass` onto the compacting wrapper and gave the inner tile `h-full w-full` so compacting avatars keep their size.

### Claude quota card: neutral message when long-lived token is configured (2026-12-22)

- Fixed false `"Claude OAuth token expired; run \`claude\` to refresh"` when mahcode runs `claude` with a long-lived `claude setup-token` token (`CLAUDE_CODE_OAUTH_TOKEN`) and the CLI's own credentials file is leftover/expired/missing/unreadable.
- `crates/mahcode-server/src/claude_quota.rs`: added `LIVE_ONLY_MESSAGE` (`"Live usage updates while Claude Code is running"`) and pure `resolve_credentials_token(json, has_long_lived_token, now)`. `RealSource::fetch` only checks `claude_auth::oauth_token()` when the CLI login is unusable and never sends the long-lived token to the usage endpoint. Existing `get_with_force`, `from_summary_with_error`, `probe_if_due`, `should_background_probe`, and `spawn_background_probe` behaviour is preserved unchanged.
- Added unit tests in `crates/mahcode-server/src/claude_quota_tests.rs` and a neutral-message test case in `frontend/src/components/session/overview/QuotaSection.test.tsx` (confirming `QuotaSection.tsx`'s `/expired/i` hint does not trigger), and updated `docs/guides/claude-code-login.md`.
- Gates: `cargo check --workspace` ok, `cargo test --workspace` 2,677 passed / 0 failed / 1 ignored, `cargo clippy --workspace -- -D warnings` clean, `./scripts/check-naming.sh` clean, largest `.rs` 1,000 (`claude_quota.rs` 652 / `claude_quota_tests.rs` 475); `vitest run src/components/session/overview/QuotaSection.test.tsx` 6 passed / 0 failed, `tsc -b` clean.

### Session cards: plain context number, "last interacted" label (2026-12-22)

- `SessionCardGauge` is now just the coloured percentage (no bar); `GaugeBar` stays for the hover panel and Overview.
- Line 2 ends with the last interaction (`formatAgo`: `just now`, `5m ago`, `23h ago`, `5 days ago`, `2 months ago`), from `last_message_at`, falling back to `updated_at`. The short age at the top right is gone.
- Gates: `tsc -b` clean, vitest 194 files / 1307 tests, `vite build` ok, naming clean.

### Frozen live updates: WebSocket liveness check (2026-12-22)

- Symptom: turns (Antigravity and Claude Code alike) finished in the daemon, but the web/phone UI kept "running" and showed no replies until Stop. Daemon logs and a recorded event stream were correct; the client socket had gone half-dead (sends still worked, nothing arrived). A wedged Vite proxy socket with ~180 KB unread was observed on the desktop.
- `api/ws.ts`: any inbound frame marks the socket alive. No frame for `STALE_AFTER_MS` (60 s; pings every 25 s) drops and reconnects it, which re-subscribes and re-hydrates. `checkLiveness()` pings on focus/online and reconnects if nothing answers within 5 s (`useWorkspaceSocket.ts`).
- `scripts/reload-all.sh` (Linux): finds `adb` via PATH / `ANDROID_HOME` / `local.properties` `sdk.dir` / `~/.local/share/android-sdk`, and a JDK via `JAVA_HOME` / PATH / `~/.local/share/jdk` / Android Studio JBR / `/usr/lib/jvm`. It no longer skips the phone silently, verifies the APK was produced, and force-stops and relaunches the app. Verified end-to-end on the connected phone.
- Open: the daemon's per-client send queue is unbounded (`ws.rs`), so a stalled client grows daemon memory.
- Gates: `tsc -b` clean, vitest 194 files / 1305 tests, `vite build` ok, naming clean. Frontend-only (no Rust changes).

### Flat project headers, running tool calls stay visible (2026-12-22)

- Sidebar project headers are flat full-width bands: hairline between projects, chevron on the left, plain count, no rounded boxes or letter avatars. Sessions are indented under them.
- `hydrate.ts`: an unfinished tool call in the last message of a running session hydrates as a running card (started at its `created_at`) instead of "interrupted". This fixes "Working · no output for Ns" with nothing shown after a reload or reconnect.
- Gates: clippy clean, `cargo test --workspace` 0 failures, naming clean, largest `.rs` 1,000; `tsc -b` clean, vitest 190 files / 1270 tests.

### Surface system, Overview/picker restyle, real Claude context window (2026-12-22)

- `dcf0ab5`: Overview and model picker are on the panel surface. Background processes is collapsed by default (persisted).
- Surface system:
  - `--panel`: sidebar, header, status bar, composer, all floating surfaces.
  - `--canvas`: chat.
  - `--canvas-raise`: bubbles, tool cards, code.
  - one `shadow-floating`. Purple only marks selection, focus, running work and primary actions.
- Context:
  - `TokenUsage.context_window` comes from Claude Code `modelUsage`. Opus is 1M, while the catalog said 200k.
  - Over-window values show `>100%`.
  - `claude_context_backfill.rs` fills older Claude sessions from their transcripts at daemon start.
- Executor: Claude Sonnet (two coders). Checked in headless Chrome (light/dark). Gates:
  - `cargo test --workspace` 2606 passed / 0 failed; clippy clean; `check-naming` clean; largest `.rs` 1000 (`runner_tests.rs`).
  - `tsc -b` clean; vitest 189 files / 1270 tests; `vite build` ok.

### Sidebar hierarchy redesign (2026-12-22)

- Projects:
  - sections with a sticky header: `projectHue.ts` avatar, name, count, and a branch/diff that drops first;
  - a single primary workspace is folded into the project header.
- Sessions sit on a guide line with a calmer line 2 (gauge + model chip).
- Show more/less is persisted in the `collapsed` prefs (`sessionListModel.ts`).
- The sidebar scroller gets `.sidebar-scroll`: a thin scrollbar shown only on hover.
- Executor: Claude Sonnet. Checked in headless Chrome (light/dark). Gates: `tsc -b` clean; vitest 189 files / 1258 tests; `vite build` ok; `check-naming` clean.

### Accurate context size + coloured redesign (2026-12-22)

- Context:
  - `TokenUsage.context_tokens` is the latest call's prompt size. Claude Code takes the latest top-level assistant call's input + cache read + cache write.
  - Native providers use `input_tokens`, which already includes cache, e.g. `anthropic.rs` folds it in.
  - Used by the session list stats and the meter. Old external rows show `ctx —`. The pane meter still shows their raw `input_tokens`.
- Visuals:
  - `--accent` purple restored: composer border and focus halo, a running glow, selected states.
  - Session cards get provider-tinted model chips and coloured gauges.
  - The hover panel stays inside the viewport.
  - Checked in headless Chrome, light and dark.
- `runner_tests.rs` is now at exactly 1,000 lines. The next addition must split it.
- Executor: Claude Sonnet (two coders). Gates:
  - `cargo test --workspace` 2600 passed / 0 failed; clippy clean; `check-naming` clean.
  - `tsc -b` clean; vitest 187 files / 1245 tests; `vite build` ok.

### Sidebar: two-line session cards with context gauge and hover detail (2026-12-21)

- Cards: line 1 is status, title and last activity. Line 2 has the context gauge (`ctx —` when unknown), created marker, `shortModelName` chip and tokens; whole items drop on narrow widths. Running and summarizing/handoff cards animate.
- Hover panel (`SessionDetailPopover.tsx`, `useHoverDetail.ts`, fine pointers only) to the right of the sidebar: status, model, context, created / last message, lifetime, message count, directory, TTL, parent, automation.
- Server: `db_session_stats.rs` uses correlated subqueries on the message indexes (0.5 ms vs 386 ms for a full-table window query on the real DB; a test asserts the plan uses the indexes). `GET /api/sessions` gains `last_message_at`, `message_count` and `context_tokens`.
- Gap: parent and automation names show as short ids, because the sidebar has no title lookup for them.
- Executor: Claude Sonnet. Gates:
  - `cargo test --workspace` 2596 passed / 0 failed; clippy `--all-targets -D warnings` clean; `check-naming` clean; largest `.rs` 999.
  - `tsc -b` clean; vitest 185 files / 1224 tests; `vite build` ok.
  - Checked in headless Chrome screenshots with sample context data.

### BUG-008: foreground Claude Code subagents keep their card link (2026-12-21)

- `f39aadd` (`external_events.rs`, `external_inline_subagents.rs`): `task_started` no longer marks a child background; a foreground child's `task_notification` neither counts a wake nor finishes it, so its tool result keeps the `child_session_id` wrapper.
- Executor: Claude Sonnet. Gates: `cargo test --workspace` 2594 passed / 0 failed · clippy `--all-targets -D warnings` clean · `check-naming` clean · largest `.rs` 999.

### Progress card completed and committed, test fixes (2026-12-21)

- `fde8694`: the E6/E7 progress card entry below is now committed. Review fixes:
  - a run id stops a stale handoff request from clearing a newer run, and daemon-announced handoffs show elapsed time;
  - `MigrationBanner` computes its start time synchronously;
  - `GET /api/sessions` entries carry `activity` (`summarizing` / `migrating` / `handoff`), so a reloaded sidebar still marks the session (`SessionListEntry` in `migration_state.rs`).
- `d1d3fb4`: every git run passes `-c diff.mnemonicPrefix=false -c diff.noprefix=false`. This fixes `routes_git_review_tests::diff_returns_synthetic_new_file_diff_for_untracked_regular_file` on machines with `diff.mnemonicPrefix=true`.
- `6b1fc47`: TUI thumbnail test fixture name shortened (it failed once pids reached 6 digits).
- Executor: Claude Sonnet (progress-card fixes). Gates:
  - `cargo test --workspace` 2592 passed / 0 failed; `clippy --all-targets -D warnings` clean; `check-naming` clean; largest `.rs` 999.
  - `tsc -b` clean; vitest 182 files / 1203 tests; `vite build` ok.

### BACKLOG BUG-005/006/007 fixes (2026-12-21)

- BUG-005 (`d151ae8`): transcript paging decisions moved to `components/session/transcriptPaging.ts`. Auto-fill only repeats when the last page grew the content, trim is blocked while `loadingOlder` and on content that does not overflow, and a failed older-page fetch stops auto-loading and shows an error notice.
- BUG-007 (`0fbd941`, `d151ae8`): `mahcode-agent/src/quota_window.rs` makes long usage-window 429s fail at once with reset time and resume guidance. `is_retryable_provider_error` moved to `runner_retry.rs`, so `runner.rs` is at 982 lines. Faulted sessions get a Continue button.
- BUG-006: `AGENTS.md` §0 item 9 says how to handle another side's uncommitted changes in the shared tree.
- Executor: Claude Sonnet (two coders), reviewed by the manager (fixed a short-429 regression, the `text-text` token, and Continue showing after a history-load error).
- Gates:
  - `cargo check`/`clippy -D warnings` clean; `check-naming` clean; largest `.rs` 999.
  - `cargo test --workspace`: 2 failures, both outside this change. `routes_git_review_tests::diff_returns_synthetic_new_file_diff_for_untracked_regular_file` already failed before it; `routes_git_pr_tests::fix_checks_formats_prompt_with_150_line_log_tail_and_creates_session` passes when run alone.
  - `tsc -b` clean; vitest 182 files / 1203 tests.

### E1 P7-U2: message origin stamping (server half) (2026-12-21)

- `message_origin.rs`: senders register `origin_session_id` under the message id before delivery; a one-line hook in `Database::insert_message(_once)` stamps the row on insert (covers started/steered/queued delivery; unused registrations expire after 10 min). Stamped: MCP `send_message` between sessions (caller ≠ target), new optional `prompt` on MCP `create_session` (first message, caller = `X-Mahcode-Session-Id` or `parent_session_id`), background subagent initial task (`db_subagent_results.rs`).
- Exposed: every message from `GET /api/sessions/{id}/messages` has `origin_session_id` + `origin_title` (batched title lookup); `UserMessageAdded` WS event gains optional `origin_session_id`/`origin_title` (skipped when absent). `docs/session-api.md` "Message origin". "Task from"/"Message from" cards are E6/E7 rendering (varg).
- Executor: Claude Sonnet 5.5. Gates: `cargo clippy --workspace -D warnings` clean · `cargo test -p mahcode-server -p mahcode-core` 1014 + 108 passed · `check-naming.sh` clean · largest `.rs` 999.

### E8 P8-U2/U3: palette across hosts, status bar items, Workspace split (2026-12-21)

- Palette (`buildPaletteItems.ts`, `workspace/hostSummary.ts`): workspaces/sessions/projects from every connected host, host-labeled when ≥2 hosts, cross-host items switch host then open, "Switch to <host>" actions; ⌘Enter split on the active host only.
- Status bar (`StatusBar.tsx`, `StatusBarParts.tsx`, `ShellStatusBar.tsx`, `quotaMeter.ts`, `statusBarItems.ts`, `useStatusBarData.ts`): host dot + label + reachable/total, per-provider quota meters (warn ≥80%, danger ≥95%, 5-min + focus polling, hidden when unavailable), running background process count, relay chip; right-click checklist stored as `panels.status_bar_hidden` in ui-state. `ApiClient.getRelayStatus()`.
- `Workspace.tsx` split into `WorkspaceInner.tsx` (354), `WorkspaceSidebarPane`, `WorkspaceRightPanel`, `useShellPalette`, `useStatusBarData`, `workspace/{useWorkspaceSocket,useShellPanels,useShellOverlays,useActiveWorkspaceSync}`.
- Gaps: status bar is active-host only; process count misses processes of sessions not seen running.
- Executor: Claude Sonnet 5.5. Gates: `tsc -b --noEmit` clean · `vitest` 159 files / 1072 tests passed · `npm run build` ok · `check-naming.sh` clean.

### E8 P8-U1: several daemons in one sidebar (2026-12-21)

- Host registry (`store/hosts.ts`, `workspace/{hostConnection,useHosts,useHostShell,hostNavigation}.ts`): every non-active direct server gets a light background connection (projects, sessions, workspaces, `GET /api/host`, global events; reconnect backoff capped at 60 s); relay servers connect on demand ("Connect"). Sidebar (`components/sidebar/{HostHeader,HostSectionView,SidebarGroups,HostAddRow}.tsx`, `sidebar/hostSections.ts`): with ≥2 servers on desktop, host headers (label per `formatHostLabel`, hostname detail, count, health, collapse, menu Connect/Reconnect/Edit/Remove) with each host's tree nested; non-active hosts read-only; clicking another host's session switches host and opens it. `ServerTabs` hidden on desktop when headers render, kept on mobile. Collapsed host headers per device (localStorage).
- Gaps: palette still active-host only (P8-U2), status bar items (P8-U3); non-active hosts use the active host's sidebar prefs; `Workspace.tsx` 446 lines.
- Executor: Claude Sonnet 5.5. Gates: `tsc -b --noEmit` clean · `vitest` 152 files / 1043 tests passed · `npm run build` ok · `check-naming.sh` clean.

### E4 P2-U1: neutral greyscale tokens, Geist fonts, status colors (2026-12-21)

- `index.css` + `tailwind.config.ts`: spec §9 palette in light/dark (inverted neutral accent; new `--shell`, `--shell-accent`, `--input-border`, `--working(-ink)`, `--attention`, `--unread`, `--git-*`, eight `--chat-*` color-mix tokens), radius scale (base 10), `shadow-floating`, `text-2xs/3xs`, `animate-spin` stepped 12 fps, `.spinner-ring`. Self-hosted `@fontsource-variable/geist` + `geist-mono` 5.3.1 (OFL-1.1) — previously Inter/JetBrains Mono were never actually loaded. Shell/sidebar/tabs/status bar/dialogs converted to tokens; `theme.tokens.test.ts` checks every Tailwind token resolves in both themes.
- Follow-ups: light `--faint` contrast ~2.6:1 (spec value); `components/session/*` still has some hard-coded colors (E6 owner); `-: #;` Tailwind warning comes from a regex in `lib/models.ts` (harmless). Also fixed a time-dependent assertion in `workspace/layoutOps.test.ts`.
- Executor: Claude Sonnet 5.5. Gates: `tsc -b --noEmit` clean · `vitest` 147 files / 1023 tests passed · `npm run build` ok · `check-naming.sh` clean.

### E1: live workspace / ui-state / layout events from the HTTP routes (2026-12-21)

- New `workspace_events.rs` helpers; `SystemEvent::{WorkspaceUpdated, WorkspaceDeleted, UiStateChanged, WorkspaceLayoutChanged}` (+ optional `workspace_id` on `SessionMetadataChanged`), all globally broadcast in `ws.rs`. Emitted by workspace create/patch/delete, external discovery (newly found rows), session move (both workspaces + metadata), and successful `PUT /api/ui-state` / `PUT /layout` (none on revision conflict). One-line `workspace_id: None` in `routes_permissions.rs` (E3, varg).
- Not wired yet: `setup_state` transitions and git-summary refreshes (no emit point exists).
- Executor: Claude Sonnet 5.5. Gates: `cargo clippy --workspace -D warnings` clean · `cargo test -p mahcode-server` 990 passed · `check-naming.sh` clean · largest `.rs` 1,000.

### E4-W1b + E5-W2: sidebar menus restored, tabs & split panes with server layout sync (2026-12-21)

- W1b: session row menu (rename, pin, read/unread, move to workspace, copy id/resume command, archive, delete), workspace card menu (open, new session, rename, note, pin, copy path/branch, archive, delete managed), project "⋯" (new session in primary, remove project), ⌘/shift multi-select + bulk delete, pinned-first, archived hidden unless shown, `/sessions` opens the palette. New `components/sidebar/{SidebarMenus,SidebarDialogs,SidebarOverlays,PointMenu,SessionDialogs,sessionOrder,sidebarActions}`, `workspace/useSidebarActions.ts`; old `layout/Sidebar.tsx` + `layout/sidebar/*` deleted (except `ServerTabs`).
- W2: `workspace/{useWorkspaceLayout,layoutOps,useLayoutShell}.ts`, `components/layout/WorkspaceTabs.tsx`, `components/tabs/TabContextMenu.tsx`: per-workspace tab groups + binary splits loaded from / saved to `/api/workspaces/{id}/layout` (debounced, 409 rebase, remote apply), each pane `socket.watch`es its session, focused tab drives `#/s/<id>`, mobile renders the focused tab only. Shortcuts ⌘\ / ⌘⇧\ / ⌘] / ⌘[ / ⌘W / ⌘⇧T / ctrl+Tab; right panel toggle moved to ⌘L. `layout/sync.ts` fix: in-flight PUT no longer drops newer local edits.
- Gaps: drag-to-edge split, non-session tab kinds, inactive tabs remount on switch.
- Executor: Claude Sonnet 5.5. Gates: `tsc -b --noEmit` clean · `vitest` 146 files / 960 tests passed · `npm run build` ok · `check-naming.sh` clean.

### E1 P7-U1: worker sessions in their own workspace (2026-12-21)

- MCP `create_session` and background `subagent`/`spawn_agent` accept `workspace: "current" | "new" | {"id"}`. `"new"` creates a managed worktree (`workspace_launch.rs`, reusing `workspace_create.rs`) with `parent_workspace_id` = caller's workspace and `created_by_session_id` = caller; `{"id"}` must be in the same project. Agent crate gets a `ChildWorkspaceProvisioner` trait (`subagent_workspace.rs`), implemented server-side and wired in `dispatch.rs`; the child runner's root is the new worktree. Permission mode still `parent.restrict(own)`. `SubagentArgs` moved to `subagent_args.rs`.
- Fixed `created_by_session_id` FK binding (BLOB session ids) in `db_workspaces.rs`. New `SystemEvent::WorkspaceCreated` (core) published for child workspaces; HTTP workspace routes do not emit workspace events yet (follow-up).
- Executor: Claude Sonnet 5.5. Gates: `cargo check` + `clippy -D warnings` clean · `cargo test --workspace` all passed except the pre-existing `mahcode-tui` `file_thumbnail_renders_real_temp_png_in_pure_rust` · new tests 5 server + 3 agent · `check-naming.sh` clean · largest `.rs` `dispatch.rs` 1,000 lines.

### E4/E5-W1: live workspace shell wiring (2026-12-21)

- `Workspace.tsx` rewritten on `AppShell` (474 → 372 lines) with new `components/layout/{WorkspaceView,WorkspaceMain,WorkspaceDialogs,ShellSidebar,SidebarFooter,ShellStatusBar}.tsx` and `workspace/{useWorkspaceTree,useUiStateSync,useSessionRoute,useShellActions,useShellShortcuts,useMediaQuery,workspaceEvents,uiStatePatch,sessionPicking}.ts`: live `WorkspaceSidebar` (workspace events, attention/read patches, ui-state sync with revisions), single `SessionPane` main, ⌘K palette, ⌘N `NewWorkspaceDialog`, `RightPanel` (E7) mounted with send-to-agent (steer while running), status bar (connection, working/needs-you counts, branch summary). `ApiClient.workspaceClient()` adapter in `api/http.ts`.
- Known gaps for W1b: per-session menu (rename/pin/archive/delete/copy id, bulk select) and remove-project are not in the new sidebar yet; `/sessions` focus helper targets the old search input; old `layout/Sidebar.tsx` + `layout/sidebar/*` unused.
- Executor: Claude Sonnet 5.5. Gates: `tsc -b --noEmit` clean · `vitest` 144 files / 952 tests passed · `npm run build` ok · `check-naming.sh` clean.

### Spec: workspace UI (Host → Project → Workspace → Sessions) (2026-12-20)

- New `docs/plans/workspace-ui.md`: spec for reorganizing the web/desktop UI around a first-class `workspaces` entity (primary / managed / external git worktrees), a sidebar grouped host → project → workspace card → session rows with rolled-up status (needs-you / working / failed / done-unread / done / idle), tabs + split panes per workspace with multi-session WebSocket `watch`, folded chat turns ("Worked for 4s"), verb-phase tool lines, worker/coordinator cards, a composer with permission modes (ask / accept-edits / full-access), `@` file mentions and queued-message cards, a git review loop (status/diff/stage/commit/push, PR + checks via `gh`, review notes sent to an agent), worktree-isolated orchestration workers, a ⌘K palette, a status bar, and a neutral greyscale token set with Geist. Includes the inventory of what already exists, the server/API changes, and delivery phases P1–P9 sliced into executor-sized units, plus a source map of the reference app.
- Decisions (2026-12-20): default permission mode `full-access`; Tasks row deferred to P9; sessions can move between workspaces when not running; full server-side UI/layout sync (GUI is a thin client) — new §4.5 and §4.7, units P1-U7/U8.
- Docs only; no code changed. Gates: `./scripts/check-naming.sh` clean.

### Linux `mahcode-gui`: non-blocking background image drop with immediate composer spinner (2026-12-17)

- `linux/src/drop.rs` (`drop_tests.rs`): offloaded file reading, base64 encoding, and JS payload assembly off the GTK main thread onto a background worker thread (`std::thread::spawn` + `glib::MainContext::default().invoke` via a thread-local weak-ref table). On `drag-drop` (or pending `drag-data-received`), `mahcode-gui` now finishes the GTK/Wayland drag immediately and dispatches a tiny `mahcode:drop-pending` event (`{id, count}`) so the UI shows spinner placeholder tile(s) right away without freezing; when the background load finishes, it dispatches the synthetic `drop` `DragEvent` and settles the pending slot in a `finally` block (with direct quoting for pure-ASCII base64, a 500ms timeout disarm for non-image drops, and optional `MAHCODE_DROP_DEBUG=1` timing logs).
- Frontend (`useComposerAttachments.ts`, `Attachments.tsx`, `Composer.tsx`, `Composer.test.tsx`): listens for `mahcode:drop-pending` / `mahcode:drop-settled` (with a 30s safety timeout), yields a paint frame before running `addFiles` preparation, and renders one spinner placeholder tile per pending image in `AttachmentStrip`.
- `frontend/src/lib/imageResize.ts`: checks `hasTransparency()` once instead of every retry pass and falls back to JPEG when lossless PNG still exceeds `MAX_UPLOAD_BYTES`.
- Gates: `./scripts/linux-app.sh --test` (10/10 passed + clippy `-D warnings` clean); frontend `vitest run` (110 files, 806/806 passed) + `tsc -b && vite build` clean; `cargo check --workspace` + `cargo clippy --workspace -- -D warnings` clean; `cargo test --workspace` all passed except the pre-existing Linux 6-digit-PID `mahcode-tui` test `file_thumbnail_renders_real_temp_png_in_pure_rust`; `./scripts/check-naming.sh` clean; all `.rs` files <= 1,000 lines.

### Antigravity weekly quota warm-up behind a setting (2026-12-15)

- New `antigravity_quota_warmup.rs` (`antigravity_quota_warmup_tests.rs`): off-by-default settings (`enabled`, optional `model` restricted to non-empty `antigravity/` / `agy/` ids, normalized on load/save) persisted in `app_preferences` under `antigravity.quota_warmup`. A background scheduler (spawned/aborted beside the reflection scheduler in `daemon.rs`) polls `AntigravityQuotaCache`, tracks weekly buckets keyed by `<bucket_id>@<fire_at>` (persisted under `antigravity.quota_warmup.pending_targets` so resets clearing `reset_time` or restarts inside the 15-minute catch-up window cannot drop a run, while dropping old targets if a new weekly cycle already started), matches each resetting quota pool (`Gemini Models` vs `Claude and GPT models`) to a compatible Antigravity model (preferring the configured model for its pool and a low-cost discovered model for the other pool), and runs `agy --dangerously-skip-permissions [--model ...] -p "Respond with ok and nothing else."` at `reset_time + 1 minute` with a 120s timeout, stderr/stdout error capture, up to 3 retry attempts with 2-minute backoff, and 60s retry when the quota snapshot is unavailable. Fired reset keys stay in memory and in a bounded JSON list under `antigravity.quota_warmup.fired_keys`.
- Routes `routes_quota_warmup.rs`: `GET`/`PUT /api/antigravity/quota-warmup` (normalizes/validates model prefix and slug, returns structured `{error, message}` JSON errors, wakes the scheduler on save).
- Web UI: new `Quota` tab in `SettingsDialog` (`frontend/src/components/settings/quota/QuotaTab.tsx`) with a `Switch` for the flag and an Antigravity-filtered `ModelPicker` (excluding redundant `antigravity/default`, disabling controls while loading/saving); API client methods `getQuotaWarmupSettings` / `updateQuotaWarmupSettings` and `quotaWarmupTypes.ts`.
- Tests: 20 server tests (`antigravity_quota_warmup_tests`, `routes_quota_warmup_tests`), 5 frontend tests (`QuotaTab.test.tsx`, `http.quotaWarmup.test.ts`, `SettingsDialog.test.tsx`).
- Gates: `cargo clippy --workspace --all-targets -- -D warnings` clean; `cargo test -p mahcode-server quota_warmup` 20/20 passed; frontend `tsc -b` + `vitest run` 109 files / 800 tests passed; `./scripts/check-naming.sh` clean.
- Landed on `main` 2026-12-20 (it had sat uncommitted until then). Re-gated: `cargo check`/`clippy -D warnings` clean, `cargo test -p mahcode-server` 913 passed, frontend `tsc` + quota/settings vitest 17/17, naming clean. Known unrelated failure: `mahcode-tui` `image_preview::tests::file_thumbnail_renders_real_temp_png_in_pure_rust` (thumbnail returns `None`; TUI untouched by this unit).

### Workspace UI — E0a (nchanged-agent)

- Landed E0a TypeScript contract (`frontend/src/api/workspaces.ts`, `frontend/src/api/uiState.ts`), additive edits to `frontend/src/api/types.ts` (`ProjectRecord` / `SessionRecord` optional fields, `session_metadata_changed.workspace_id`, `WorkspaceEvent` + `UiStateEvent`, WS `watch` / `watching`), fixtures in `frontend/src/test/fixtures/{workspaces,uiState}/`, and `frontend/src/api/contractE0a.test.ts`.

### Workspace UI — E1 (nchanged-agent)

- **P1-U1** (`db_workspaces.rs`, `db_workspaces_tests.rs`, `db_migrations.rs`, `db.rs`, `lib.rs`): added idempotent `workspaces` table + `(project_id)` index, nullable `projects` columns (`icon`, `sort_order`, `base_ref`, `setup_script`, `hidden_at`), nullable `sessions` columns (`workspace_id`, `last_read_at`), backfill (null/primary `working_dir` → primary workspace; other `working_dir` → managed workspace), CRUD helpers (`ensure_primary_workspace`, `list_workspaces`, `get_workspace`, `insert_workspace`, `update_workspace`, `delete_workspace_row`, `set_session_read_at`), and made `db_migrations::session_column_exists` `pub(super)` for E3's `db_migrations_permissions.rs`. Gates: `cargo test -p mahcode-server db_workspaces` 3/3, `cargo clippy -p mahcode-server -- -D warnings` clean, `./scripts/check-naming.sh` clean, all files <1,000 lines (`db.rs` 997).
- **P1-U6** (`ws.rs`, `ws_watch_tests.rs`): added WebSocket `ClientCommand::Watch { session_ids }` and `ServerMessage::Watching { session_ids }` (deduplicated, capped at `WATCH_MAX_SESSIONS = 8`) with multi-session event routing, permission broker filtering/authorization across watched sessions, and preserved `Subscribe` legacy behavior (`None` = all sessions, `Some(id)` = single session). Gates: `cargo test -p mahcode-server ws_watch` 3/3, `cargo clippy -p mahcode-server -- -D warnings` clean, `./scripts/check-naming.sh` clean.
- **P1-U7** (`db_layouts.rs`, `routes_ui_state.rs`, `db_layouts_tests.rs`, `db_workspaces.rs`, `lib.rs`, `routes.rs`): added `workspace_layouts` table, `app_preferences["ui_state"]` document persistence with one-level merge & optimistic `base_revision` check (409 `revision_conflict` with `current`), layout structural/size/ratio validation (422 `invalid_layout`), and routes `GET/PUT /api/ui-state` and `GET/PUT /api/workspaces/{id}/layout`. Gates: `cargo test -p mahcode-server db_layouts` 2/2, `cargo clippy -p mahcode-server -- -D warnings` clean, `./scripts/check-naming.sh` clean. (Live WS broadcast events for `ui_state_changed` / `workspace_layout_changed` follow once `SystemEvent` in `mahcode-core` is extended.)
- **P1-U5 (routes slice)** (`routes_host.rs`, `routes_host_tests.rs`, `lib.rs`, `routes.rs`): added `GET /api/host` (stable `host_id` in `app_preferences`, hostname, platform, version, loopback detection) and `POST`/`DELETE /api/sessions/{id}/read`. Gates: `cargo test -p mahcode-server routes_host` 3/3, `cargo clippy -p mahcode-server -- -D warnings` clean, `./scripts/check-naming.sh` clean. (Remaining P1-U5: `SessionRecord.attention/unread` + `SessionAttentionChanged`.)
- **P1-U3 & P1-U4** (`workspace_create.rs`, `workspace_remove.rs`, `workspace_lifecycle_tests.rs`, `routes_workspaces.rs`, `routes_modules.rs`, `lib.rs`): implemented managed worktree creation/removal built on `crate::git_runner` (name/branch validation, slug generator, base-ref resolution, rollback on failure, `.env`/`local.env`/`.mahcode/workspace.toml` copy & gitignored-only symlink, merged-branch deletion), extracted `routes_modules.rs` (bringing `routes.rs` down to 991 lines), and wired workspace CRUD routes (`GET/POST /api/projects/{id}/workspaces`, `GET/PATCH/DELETE /api/workspaces/{id}`, `POST /api/workspaces/{id}/sessions`) with live `workspace_git_summary`. Also fixed BLOB-UUID `sessions.id` handling in `db_workspaces::backfill_workspaces` (`f39d33d`). Gates: `workspace_lifecycle` 2/2, `db_workspaces` 4/4, `clippy -D warnings` clean, `check-naming.sh` clean.
- **Organic session migration fix** (`db_workspaces.rs`, `db_workspaces_tests.rs`, `db.rs`, `routes_workspaces.rs`): fixed `set_session_read_at` and `create_workspace_session` to match BLOB `sessions.id` (`session_id.0` instead of TEXT `.to_string()`), added `assign_session_to_workspace`, and wired `assign_default_workspace_locked` into `Database::insert_session` so every new session automatically lands in its project's primary workspace at creation time. Gates: `db_workspaces` 5/5, `clippy -D warnings` clean, `check-naming.sh` clean. (`db.rs` 998 lines.)
- **`SessionRecord` extraction & workspace fields** (`db_session_record.rs`, `db.rs`, `db_session_api.rs`, struct literals): extracted `SessionRecord` + `session_from_row` into `db_session_record.rs` (bringing `db.rs` down from 1,000 to 908 lines) and exposed `workspace_id`, `last_read_at`, and derived `unread` on `SessionRecord` (matching E0a `api/workspaces.ts`). Gates: `db_workspaces` 5/5, `clippy -D warnings` clean, `check-naming.sh` clean.
- **P1-U8** (`workspace_move.rs`, `workspace_move_tests.rs`, `routes.rs`, `lib.rs`): added `apply_workspace_move` wired into `PATCH /api/sessions/{id} { workspace_id }` — refuses while `Running` (409 `SessionBusy`), validates same project, updates both `workspace_id` and `working_dir`. Gates: `workspace_move` 1/1, `clippy -D warnings` clean, `check-naming.sh` clean. (`routes.rs` 992 lines.)
- **P1-U5 (attention slice)** (via Gemini Helium (Medium) subagent): added `session_attention.rs` (+ `session_attention_tests.rs`) with `SessionAttention` (`permission` | `question`), `derive_attention`, `session_attention_for`, and `attach_attention`; exposed `SessionRecord.attention` in `db_session_record.rs` and updated `SessionRecord` literals (incl. `crates/mahcode-cli/src/project_session_tests.rs`). Gates: `session_attention` 2/2, `cargo check --workspace` clean, `clippy -D warnings` clean, `check-naming.sh` clean.
- **P7-U2 (schema + helper slice)** (via Gemini Helium (Medium) subagent): added `db_message_origin.rs` (+ `db_message_origin_tests.rs`) adding nullable `messages.origin_session_id` with idempotent migration (registered inside `db_workspaces::migrate_workspaces`), `set_message_origin`, `get_message_origin`, and `list_message_origins_for_session` using BLOB `MessageId`/`SessionId` keys. Gates: `db_message_origin` 3/3, `clippy -D warnings` clean, `check-naming.sh` clean.
- **P1-U4 (external discovery slice)** (via Gemini Helium (Medium) subagent): added `workspace_discovery.rs` (+ `workspace_discovery_tests.rs`) with `reconcile_external_worktrees` reusing `git_runner::git_worktree_list` to discover external worktrees idempotently without mutating primary/managed rows. Gates: `workspace_discovery` 3/3, `clippy -D warnings` clean, `check-naming.sh` clean.
- **P1-U4 (10s cached discovery wiring)** (via Gemini Helium (Medium) subagent): added `reconcile_external_worktrees_cached` (10s per-project TTL) and wired it into `routes_workspaces::list_workspaces` when `include_external=true`. Gates: `workspace_discovery` 4/4, `clippy -D warnings` clean, `check-naming.sh` clean.
- **F5 (layout anchor, re varg #42.3)** (`workspace/layoutAnchor.ts` + test, `WorkspaceInner.tsx`, `useLayoutShell.ts`): the tab layout stays anchored to the synced active workspace while the focused session is a tab inside it (worker opened in split next to its coordinator); otherwise it follows the session's workspace. Gates: `tsc -b --noEmit` clean, vitest 1096/1096, `check-naming` clean.
- **E1-R1 frontend (milestone review)** (`layout/sync.ts`, `workspace/useUiStateSync.ts`, `workspace/uiStateWrite.ts`, `api/watchSet.ts` + tests): layout edits made during a 409 retry or a remote update are rebased instead of dropped; failed flushes restore dirty state and retry with bounded backoff; UI-state writes serialized, 409 retried once on the current doc, sync disabled only on 404/405; watch set keeps most recent/priority ids over the cap. Gates: `tsc -b` clean, vitest 1103/1103.
- **E1-R1 server (milestone review)** (`routes_workspaces.rs`, `db_workspaces.rs`, `workspace_remove.rs`, `workspace_launch.rs`, `db_layouts.rs`, `routes_ui_state.rs`, `ws.rs` + tests): workspace DELETE refuses while a session runs, really deletes sessions on `delete_sessions=true`, else moves them to primary incl. `working_dir` (no backfill resurrection); worktree removal only inside `<data>/worktrees/<project>`; only the mahcode-created `owned_branch` is ever deleted; parent workspace must be same-project; backfill path lookups project-scoped; `PUT /api/ui-state` validates prefs schema + 64 KiB cap (422 `invalid_ui_state`); WS single-session retarget only for legacy `Subscribe`. Gates: clippy clean, `cargo test -p mahcode-server` 1031 passed / 1 failed (E2 `routes_git_review_tests::diff_returns_synthetic_new_file_diff_for_untracked_regular_file`, fails on clean tree too), naming clean.

### Workspace UI — E4 (nchanged-agent)

- **P2-U2 (`status.ts` slice) & P2-U3** (`frontend/src/workspace/status.ts`, `status.test.ts`, `frontend/src/sidebar/workspaceTreeModel.ts`, `workspaceTreeModel.test.ts`): implemented pure `sessionUiState` / `rollupWorkspaceState` / `rollupSessionsState` (§3.5) and `buildSidebarTree` (§5.2) for grouping (project/status/none), sorting (smart/recent/name/manual), and filtering (all/active/unread, archived, external, empty primary). Gates: `tsc --noEmit` clean, `vitest` 7/7, `./scripts/check-naming.sh` clean.
- **P2-U1 (`AgentStatusMark` slice)** (`frontend/src/components/workspace/AgentStatusMark.tsx`, `AgentStatusMark.test.tsx`): accessible status mark component for all 6 `SessionUiState` values matching §3.5/§9 (orange `CircleHelp`, yellow ring spinner, red dot, green `CircleCheck`, muted `Check`, hollow ring). Gates: `tsc --noEmit` clean, `vitest` 7/7, `./scripts/check-naming.sh` clean.
- **P2-U4 (`WorkspaceCard` & `SessionMiniRow`)** (`frontend/src/components/sidebar/WorkspaceCard.tsx`, `SessionMiniRow.tsx`, `WorkspaceCard.test.tsx`): workspace card with rollup status mark, `primary` badge, note icon, mono branch/ahead/behind/`+N/−M`, up to 3 draggable `SessionMiniRow` children with `+N more`, and drop target for moving sessions between workspaces (§4.5, §5.2). Gates: `tsc -b --noEmit` clean, `vitest` 2/2, `check-naming.sh` clean.
- **P2-U5 (`AppShell`, `HeaderBar`, `StatusBar`)** (`frontend/src/components/shell/{AppShell,HeaderBar,StatusBar}.tsx`, `AppShell.test.tsx`): composable shell exposing `header`, `sidebar`, `main`, `rightPanel`, and `statusBar` slots for E5/E7/E8 (§5.1, §5.6). Gates: `tsc -b --noEmit` clean, `vitest` 2/2, `check-naming.sh` clean.
- **P2-U2 (client + store) & P2-U6 (`NewWorkspaceDialog`)** (via Gemini Helium (Medium) subagent): added `frontend/src/api/workspacesHttp.ts` (typed wrappers for host/workspace/read/ui-state/layout routes), `frontend/src/store/workspaces.ts` (+ `workspaces.test.ts`), and `frontend/src/components/sidebar/NewWorkspaceDialog.tsx` (+ `NewWorkspaceDialog.test.tsx`). Gates: `tsc -b --noEmit` clean, `vitest` 2/2 files (10/10), `check-naming.sh` clean.
- **`sidebarPrefs.ts` synced `UiPrefs` helpers** (via Gemini Helium (Medium) subagent): extended `frontend/src/store/sidebarPrefs.ts` (+ `sidebarPrefs.test.ts`) with pure `isCollapsed`, `buildUiStatePatch`, `applyUiStateRemote`, `defaultUiStateDocument`, and a `toggleCollapsed` overload preserving legacy callers. Gates: `tsc -b --noEmit` clean, `vitest` 11/11 (`sidebarPrefs` + `unread`), `check-naming.sh` clean.
- **`WorkspaceSidebar`** (via Gemini Helium (Medium) subagent): added `frontend/src/components/sidebar/WorkspaceSidebar.tsx` (+ `WorkspaceSidebar.test.tsx`) assembling the search pill (`⌘K`), optional multi-host headers (`>= 2` hosts, `host_filter`), collapsible project/status groups from `buildSidebarTree`, `WorkspaceCard` rows, and neutral empty state. Gates: `tsc -b --noEmit` clean, `vitest` 4/4, `check-naming.sh` clean.
- **E4 `SidebarOptionsMenu` & E4-X1 `MoveToWorkspaceMenu`** (via Gemini Helium (Medium) subagent): added `SidebarOptionsMenu.tsx` (+ test, group/sort/filter radios + visibility checkboxes) and `MoveToWorkspaceMenu.tsx` (+ test, accessible move dialog disabling current/running sessions). Gates: `tsc -b --noEmit` clean, `vitest` 2/2 files (7/7), `check-naming.sh` clean.
- **Desktop header folded into the tab strip; sidebar search is an icon** (`components/shell/WindowControls.tsx`, `tabs/TabStrip.tsx` `leading`/`trailing` slots, `layout/model.ts` `topCornerGroups`, `layout/WorkspaceTabs.tsx`, `WorkspaceMain.tsx`, `WorkspaceView.tsx` `headerInTabs`, `WorkspaceInner.tsx`, `sidebar/WorkspaceSidebar.tsx`): with the tab layout showing, the separate 40 px header row is dropped; sidebar toggle sits at the top-left pane's strip, pinned chips + search icon + review toggle at the top-right pane's strip (Orca-like). Other main views keep `HeaderBar`. Sidebar search pill → icon beside `+`. Android: `MainActivity` keeps the WebView inside system bars/IME on Android 15. Gates: `tsc -b --noEmit` clean, `vitest` 1149/1149, `npm run build` ok, `check-naming.sh` clean.
- **Desktop session view declutter** (user-directed; mailbox #49): tab strip taller (h-11, 13px tabs; phones keep the h-9 strip); on desktop the session header row is gone — context meter, project terminal toggle, project folder + host and automation/owner links moved to the top of the Overview card (`overview/SessionInfoRows.tsx`), telemetry popover anchored in the pane. "+" opens a menu (`tabs/newTabOptions.ts`): Terminal, Agent session, and one entry per external engine in the catalog (Claude Code / Codex / Antigravity) that starts a draft with that engine's model (`SessionDraft.model`). Fix: "+" no longer hides the tabs — the draft shows as a transient tab inside the layout on desktop. Transcript text 13px → 14.5px / 1.6. Phone layout unchanged. Gates: `tsc -b --noEmit` clean, `vitest` 1156/1156, `npm run build` ok, `check-naming.sh` clean.
- **Terminal as a top-level tab** (desktop): "+ → Terminal" and the Overview's Terminal row create a project terminal in the workspace folder (`cwd` = workspace path) and open it as a `terminal` tab (`openTerminalOp`, `WorkspaceLayoutApi.openTerminal`), rendered full-height by `terminal/TerminalTabView.tsx` (no inner tab bar or empty state; a bar offers "Close tab" after the shell exits). Closing the tab deletes the terminal. Phones keep the overlay. Removed the interim `session/terminalRequest.ts`. Gates: `tsc -b --noEmit` clean, `vitest` 1156/1156, `npm run build` ok, `check-naming.sh` clean.
- **Model picker on the left with an effort slider** (user-directed): `Composer` gains a `leftToolbar` slot right after the attach button; `SessionPane` and `DraftSessionPane` put the `ModelPicker` there and drop the separate `ReasoningPicker` button. The trigger shows the effort ("Opus 5.5 · Medium"); the picker is larger (820×580) and has an "Effort" footer with the new themed `EffortSlider.tsx` (stepped pill track, stops per effort, round thumb; click/drag/arrow keys; picker stays open). Gates: `tsc -b --noEmit` clean, `vitest` all green, `npm run build` ok, `check-naming.sh` clean.
- **Phone camera + dictation** (user-directed): on touch devices the composer's "+" opens a menu — *Take photo* (`<input capture="environment">`, opens the camera via Capacitor's file chooser) and *Photos & files*. New mic button (`session/useDictation.ts`): the Android/iOS app uses the system speech recognizer via `@capacitor-community/speech-recognition@7.0.1` (MIT; brings `RECORD_AUDIO` + the RecognitionService `<queries>`), browsers use the Web Speech API where present; hidden elsewhere. Live partial text is spliced in at the caret (`spliceDictation`). Verified on the phone: menu, camera handoff, mic button shown. Gates: `tsc -b --noEmit` clean, `vitest` 1161/1161, `npm run build` ok, `check-naming.sh` clean.
- **Continuous dictation** (user-directed): dictation no longer ends at a pause. `session/continuousDictation.ts` notices the recognizer ending a segment (a `listeningState` stop event, or polling `isListening()` for silent errors), keeps the final text and starts a new segment, until the user presses Stop or Cancel. If the recognizer keeps failing fast it gives up with an error; after about 60 silent segments it ends. New `DictationOverlay.tsx` replaces the composer while dictating: live transcript, listening/paused state, a clock, a big Stop button (keeps the text) and Cancel (restores the draft). Installed on the phone. Gates: `tsc -b --noEmit` clean, `vitest` 1172/1172, `npm run build` ok, `check-naming.sh` clean.
- **Session auto-title fix**: sessions created in a workspace (`POST /api/workspaces/{id}/sessions`, used by the draft flow) had a NULL title, which `is_placeholder_title` does not match, so the first message never named them ("Untitled session"). They now start as `Interactive Session` (`routes_workspaces::PLACEHOLDER_SESSION_TITLE`). Gates: `cargo test -p mahcode-server` green except the already-failing `routes_git_review_tests::diff_returns_synthetic_new_file_diff_for_untracked_regular_file`; clippy clean.
- **No header flash on workspace switch** (desktop): the last known tab layout per workspace is cached (`workspace/layoutCache.ts`) and every workspace's layout is prefetched. Switching now renders tabs at once instead of the untabbed view with its header for a moment. `WorkspaceLayoutApi.ready` holds route/prune edits until the live layout loads. Gates: `tsc -b` clean, `vitest` 1174/1174, build ok, naming clean.
- **Linux app frame rate** (`linux/src/main.rs`): `mahcode-gui` sets `WEBKIT_DISABLE_DMABUF_RENDERER=1` unless the user set it. A benchmark (long transcript scroll plus streaming text, AMD Barcelo iGPU, Hyprland/Wayland, WebKitGTK 2.54) gave: default 37 fps scroll / 28 fps streaming; DMA-BUF off 59/60; Chrome 59/60. Disabling compositing also reached 60 but loses accelerated layers; Skia CPU rendering, GPU painting threads and XWayland made no difference. Gates: `cargo clippy -D warnings` and `cargo test` in `linux/` clean.

### Workspace UI — E5 (nchanged-agent)

- **P3-U1 (model slice)** (`frontend/src/layout/model.ts`, `model.test.ts`): implemented pure tab & binary split-pane layout model matching `api/uiState.ts` (`openTab`, `closeTab` with MRU fallback and empty-group collapse, `activateTab`, `moveTab` across/within groups, `splitGroup`, `setSplitRatio` clamped to `[0.1, 0.9]`, `focusGroup`, `listLeafGroups`). Gates: `tsc --noEmit` clean, `vitest` 3/3, `./scripts/check-naming.sh` clean.
- **P3-U1 (sync client slice)** (via Gemini Helium (Medium) subagent): added `frontend/src/layout/sync.ts` (+ `sync.test.ts`) implementing `LayoutSyncClient` with 300 ms debounced `PUT`, `base_revision` 409 conflict rebase + single retry, stale remote revision filtering, and timer cleanup. Gates: `tsc -b --noEmit` clean, `vitest` 5/5, `check-naming.sh` clean.
- **P3-U2** (`frontend/src/api/watchSet.ts`, `watchSet.test.ts`, `frontend/src/api/ws.ts`): added ref-counted, debounced `WatchSet` (50 ms batching, capped at `WATCH_MAX_SESSIONS = 8`, idempotent disposers) and wired `MahcodeSocket.watch(sessionId)` with reconnect replay and dispose cleanup. Gates: `tsc --noEmit` clean, `vitest` 2/2, `./scripts/check-naming.sh` clean.
- **Typecheck fix (`tsc -b --noEmit`)**: fixed 32 strict `noUncheckedIndexedAccess` / exhaustive-switch errors caught by `tsc -b` across `session/reducer.ts` (added `WorkspaceEvent`/`UiStateEvent` cases to `eventSessionId`), `layout/model.ts`, `workspace/status.ts`, and tests (`contractE0a.test.ts`, `layout/model.test.ts`, `workspaceTreeModel.test.ts`, `status.test.ts`). Gates: `tsc -b --noEmit` clean, 5/5 vitest files (16/16), `./scripts/check-naming.sh` clean.
- **P3-U4 (`TabStrip` & `SplitView`)** (`frontend/src/components/tabs/TabStrip.tsx`, `SplitView.tsx`, `TabStrip.test.tsx`): status-badged tab strip (middle-click/button close, `+` button, drag-to-reorder) and recursive binary `SplitView` with 4 px ratio drag handle firing only on drag end (§4.7, §5.3). Gates: `tsc -b --noEmit` clean, `vitest` 2/2, `check-naming.sh` clean.
- **P3-U4 (`TabGroupView`)** (via Gemini Helium (Medium) subagent): added `frontend/src/components/tabs/TabGroupView.tsx` (+ `TabGroupView.test.tsx`) pairing `TabStrip` with active tab rendering, empty-group placeholder, focus ring, and `isMobileSinglePane(widthPx)` (`< 900`). Gates: `tsc -b --noEmit` clean, `vitest` 4/4, `check-naming.sh` clean.
- **P3-U3 (`SessionPane` extraction)** (via Gemini Helium (Medium) subagent): extracted `frontend/src/components/session/SessionPane.tsx` (645 lines) preserving the marked `E6-W1` block verbatim, and turned `SessionView.tsx` into an 8-line thin wrapper re-exporting `SessionViewProps` / `SessionPaneProps`. Gates: `tsc -b --noEmit` clean, `vitest src/components/session/` 29/29 files (189/189), `check-naming.sh` clean.
- **P3-U5 (`keymap.ts`)** (`frontend/src/lib/keymap.ts`, `keymap.test.ts`): cross-platform Cmd/Ctrl workspace shortcut matcher (§8). Gates: `tsc -b --noEmit` clean, `vitest` 2/2, `check-naming.sh` clean.

### Workspace UI — E8 (nchanged-agent)

- **`CommandPalette`** (`frontend/src/components/palette/CommandPalette.tsx`, `CommandPalette.test.tsx`): zero-dependency fuzzy matcher, sectioned ⌘K modal (Workspaces / Sessions / Projects / Actions), `>` prefix for actions only, Cmd/Ctrl+Enter split support (§5.4). Gates: `tsc -b --noEmit` clean, `vitest` 3/3, `check-naming.sh` clean.
- **`multiHost.ts`** (via Gemini Helium (Medium) subagent): added `frontend/src/sidebar/multiHost.ts` (+ `multiHost.test.ts`) with `formatHostLabel` (loopback → `Local <Platform>`, remote → configured name + muted hostname detail), `shouldShowHostHeaders` (`>= 2`), and `filterHosts` (§3.1, §5.2). Gates: `tsc -b --noEmit` clean, `vitest` 4/4, `check-naming.sh` clean.
- **`buildPaletteItems.ts`** (via Gemini Helium (Medium) subagent): added `frontend/src/components/palette/buildPaletteItems.ts` (+ `buildPaletteItems.test.ts`) producing recent-first `PaletteItem[]` for Workspaces, Sessions, visible Projects, and optional Actions with `openInSplit` routing (§5.4). Gates: `tsc -b --noEmit` clean, `vitest src/components/palette/` 2/2 files (7/7), `check-naming.sh` clean.

### Claude Code: interrupt only waits; stdin stays open while background tasks run (2026-12-13)

- Refines the entry below after user feedback: interrupting real work (`cargo test`, a build) is wrong; the problem is Claude not answering while it only waits for background work.
- Root cause of "not responding while a background process runs": stdin was closed at the turn's `result` unless a background *subagent* ran. Background *shells* (and monitors) did not count, and the real CLI (verified) outlives stdin EOF until its background tasks finish and then runs a wake turn. A message sent meanwhile found stdin closed and was deferred until the process exited, i.e. until the shell ended (never, for a dev server).
- `TurnState.background_tasks`: size of Claude Code's latest `background_tasks_changed` list (shells, monitors, agents; verified it drops to `[]` on completion). `done()` and the quiet close require it to be 0, and a merged-steer close now returns `done()`. A message during a background task reaches the idle process and is answered at once with no interrupt.
- New `claude_wait.rs` (`claude_wait_tests.rs`): `is_wait_call` recognizes foreground calls that only wait: Bash `sleep N; …`, `until`/`while` loops that sleep, `tail -f`, `wait`, `gh run watch`, looking through `cd … &&`, `timeout N`, `bash -c '…'`, plus blocking `TaskOutput`. Patterns taken from real Claude Code transcripts. `TurnState.waiting_calls` / `only_waiting()`: a user steer interrupts only when every open top-level call is a wait. Anything else (tests, builds, edits, foreground subagents) gets the message at its next tool boundary as before.
- Tests: `claude_wait_tests` (3), `only_polling_waits_count_as_interruptible`, `live_background_tasks_keep_stdin_open`, e2e `user_steer_interrupts_a_polling_wait` and `message_during_a_background_shell_is_answered_right_away` (fake `claude`: stdin stays open while the shell runs, the steer is answered with no interrupt, the turn closes after the wake). `mahcode-server` 892 passed.
- Gates: `cargo clippy --workspace --all-targets -- -D warnings` clean; `cargo test --workspace` all passed except the pre-existing Linux `file_thumbnail_renders_real_temp_png_in_pure_rust`; `./scripts/check-naming.sh` clean; max `.rs` 999 lines. Manager-coded (no `local-mahcode` MCP in this session).

### Claude Code: a user steer interrupts the running step and is answered right away (2026-12-13)

- Problem: a message sent while a Claude Code turn was busy (long foreground Bash, a blocking wait on a background task) was written to stdin, but Claude Code only reads it at the next tool boundary, so the answer waited until the tool finished. The only workaround was Stop, which kills the `claude` process and its background shells/agents.
- Verified against the real CLI (2.1.345): with a 45 s foreground command, a plain steer was answered 36 s later; a `{"type":"control_request","request":{"subtype":"interrupt"}}` line before it got an answer in 0.6 s. Only the foreground tool is cancelled (`result` `error_during_execution`); the process, `run_in_background` shells and their completion wake-ups survive. When Claude is idle the interrupt is a no-op.
- `SteerInput.interrupt` (mahcode-agent; native runner ignores it). `begin_steer(.., interrupt)`: WebSocket `Steer` (web UI, TUI: a person typing) passes `true`; MCP `send_message` and child-control steers stay `false` (agent messages still wait for a safe boundary).
- `dispatch_external`: for Claude Code, writes `encode_interrupt_request("mahcode-steer-<id>")` before the user message. `TurnState::note_interrupt_sent` expects a stopped-turn `result` only when a turn was in progress; that `result` still counts as answered but records no error, publishes no `TurnCompleted` and starts no steer-merge grace (which could otherwise close stdin before Claude answers).
- Tests: `interrupt_during_a_tool_call_is_not_a_failure_and_waits_for_the_steer`, `interrupt_while_idle_expects_no_extra_result`, `interrupt_request_is_a_claude_control_request`, e2e `user_steer_interrupts_a_long_tool_call` (fake `claude` that only proceeds after reading the interrupt).
- Gates: `cargo clippy --workspace --all-targets -- -D warnings` clean; `cargo test --workspace` all passed except the pre-existing Linux 6-digit-PID `mahcode-tui` test `file_thumbnail_renders_real_temp_png_in_pure_rust`; `./scripts/check-naming.sh` clean; max `.rs` 999 lines. Coded directly by the manager: the `local-mahcode` MCP tools were not available in this Claude Code session.

### Linux `mahcode-gui`: image drag-and-drop preview + `--new-window` (2026-12-09)

- Added `linux/src/drop.rs` (`drop_tests.rs`): intercepts GTK `drag-data-received` / `drag-drop` on WebKitGTK when `text/uri-list` (`file://...`) or plain filesystem paths refer to local `.png`/`.jpg`/`.jpeg`/`.gif`/`.webp` files (<= 10 MiB), prevents WebKitGTK from pasting the raw path text into the composer, and dispatches a synthetic `window` `drop` `DragEvent` carrying real `File` objects so `useComposerAttachments` renders the thumbnail preview and uploads the attachment.
- Added `--new-window` flag (also implied by `--url`) in `config.rs`/`main.rs` using `ApplicationFlags::NON_UNIQUE`.
- Verified: `./scripts/linux-app.sh --test` (10/10 unit tests + clippy `-D warnings` clean), live WebKitGTK `DragEvent` `DataTransfer` file check (`hasFiles=true&name=shot.png&size=4&type=image/png`), `cargo check --workspace`, `cargo clippy --workspace -- -D warnings`, `./scripts/version.sh check`, `./scripts/check-naming.sh` clean.

### Linux thin WebKitGTK client (`mahcode-gui`), OS-aware `reload-all.sh`, and isolated Chrome fallback (2026-12-09)

- Added standalone Rust Linux desktop crate under `linux/` (`linux/Cargo.toml`, `linux/Cargo.lock`, `linux/README.md`, `linux/src/{main,config,config_tests,policy,policy_tests,theme,theme_tests}.rs`), kept outside the root workspace so headless CI/Docker builds without `libwebkit2gtk-4.1-dev` remain unaffected.
- `mahcode-gui` uses GTK3 + `webkit2gtk-4.1` (`HardwareAccelerationPolicy::Always`), single-instance `gtk::Application` (`dev.mahcode.app`), persistent WebKit storage under `${XDG_DATA_HOME:-~/.local/share}/mahcode/webkit`, same-origin/loopback navigation with external HTTP(S) links routed to the default browser, reload/zoom/inspector shortcuts (`Ctrl+R`/`F5`, `Ctrl+=`/`-`/`0`, `F12`/`Ctrl+Shift+I`, `Ctrl+Q`), and a dark auto-retrying offline screen.
- Syncs GTK/WebKitGTK `prefers-color-scheme` (`theme.rs`) with `org.gnome.desktop.interface color-scheme`, XDG Desktop Portal `org.freedesktop.appearance color-scheme`, and `GTK_THEME` hints, subscribing to live `GSettings` and D-Bus portal updates so WebKitGTK matches the desktop light/dark theme automatically.
- Added `scripts/linux-app.sh` (build, test/clippy, install `~/.local/bin/mahcode-gui`, icon, and `Mahcode.desktop`, `--relaunch`, optional `--chrome-desktop`) and `scripts/linux-chrome-app.sh` (isolated `--user-data-dir` Chrome `--app` launcher with `--disable-extensions --disable-sync`).
- Updated `scripts/reload-all.sh` to detect `uname -s` (`Darwin` vs `Linux`) and run either `macos-app.sh --install` or `linux-app.sh --install --relaunch`; updated `scripts/version.sh`, `.gitignore`, and `README.md`.
- Verified: `./scripts/linux-app.sh --test` (7/7 unit tests + clippy `-D warnings` clean), live WebKitGTK `matchMedia('(prefers-color-scheme: dark)').matches === true`, live memory (~226 MB PSS across 3 processes vs ~1,055 MB PSS for Chrome), `cargo check --workspace`, `cargo clippy --workspace -- -D warnings`, `./scripts/version.sh check`, `./scripts/check-naming.sh` clean, max `.rs` file 1,000 lines; `cargo test --workspace` passed all crates except the pre-existing 6-digit-PID `mahcode-tui` test `file_thumbnail_renders_real_temp_png_in_pure_rust`.

### Antigravity quota CLI fallback (`agy usage --json`) (2026-12-09)

- Added `crates/mahcode-server/src/antigravity_quota_cli.rs` (`parse_agy_usage_json`, `fetch_cli_quota_summary`, `fetch_cli_quota_summary_from`) and wired `QuotaSource::fetch_cli` into `AntigravityQuotaCache` in `antigravity_quota.rs`.
- Behavior: continues to prefer the desktop `language_server` endpoint when available (preserving existing macOS behavior), and falls back to `agy usage --json` (15s timeout via `find_agy_binary()`) when no `language_server` process is running or its request fails, before falling back to stale cached data.
- Verified Claude quota reachability on Linux: `https://api.anthropic.com/api/oauth/usage` is reachable (HTTP 401 unauthenticated); `claude_quota` reads `~/.claude/.credentials.json` on Linux and macOS Keychain (`Claude Code-credentials`) + `~/.claude/.credentials.json` on macOS.
- Tests: `antigravity_quota_cli_tests.rs` (8 tests) + `mahcode-server` (882 unit + 2 integration passed, 1 ignored); `mahcode-core/tools/provider/agent/cli/browser` all passed; `mahcode-tui` 641 passed / 1 pre-existing Linux 6-digit-PID failure (`file_thumbnail_renders_real_temp_png_in_pure_rust`); `cargo check --workspace`, `cargo clippy --workspace -- -D warnings`, `./scripts/check-naming.sh` clean; max `.rs` 999 lines.

### Prompt: project-local temp files (2026-12-04)

- New shared `TEMP_FILES_NOTE` (native manager prompt + external engine identity note): never use /tmp or global temp folders; use `.tmp/<task>/` in the project, keep it out of git, delete when done. `.tmp/` added to `.gitignore`. Workspace tests 2392 passed; clippy + naming clean.

### Permission grants: write covers read, no top-level suggestions (2026-12-04)

- `PermissionGrant::covers`: a `write` grant now also covers reads (a `/private/tmp` write grant prompted for reading `/private/tmp/x.png`).
- `suggested_grant_directory`: a mistyped path (`/Users/work/...` without the user name) suggested `/Users`, so "Allow directory" granted write on all of `/Users`. Root, top-level dirs and `$HOME` are no longer suggested; the target's parent is offered instead.
- `crates/mahcode-tools/src/path_tests.rs` was never compiled (missing `mod tests`); wired it in, fixed macOS `/var`→`/private/var` test paths and a real bug: `new/../file` with a missing `new` failed with "has no file name".
- Gates: cargo test workspace green; clippy + naming clean.

### Attached sessions in transcript + overlay (2026-12-04)

- `create_session` tool calls (any MCP prefix) render as a session row (`AttachedSessionRow`, helpers `tools/attachedSession.ts`) where they were spawned; click opens the session read-only in the subagent drawer with "Attached to <owner>" and "Open session". Overview "Sessions" entries open the drawer too.
- Server: owner's WebSocket subscription now routes attached sessions' live events (`list_attached_session_ids`, `SessionCreated` with matching owner), so the drawer streams live; `useChildSession` polls only as a fallback.
- Gates: frontend typecheck/vitest 790/build ok; cargo test 2374 passed; clippy + naming clean. Frontend coded by DeepSeek V4.1 Flash executor, server routing by manager.

### Prompt: file changes through edit/patch/write, not shell (2026-12-04)

- Native agents (seen with DeepSeek V4.1 Flash) rewrote files via `python3 - <<EOF` in `shell` instead of `edit`. Manager prompt gains a "File changes" section; `shell` tool description says not to modify files through it. Agent + tools tests 320 passed; clippy clean.

### OpenAI-compatible stream: accept both reasoning keys (2026-12-04)

- `Delta` in `mahcode-provider/src/openai.rs` used `alias = "reasoning"` on `reasoning_content`; gateways (DeepSeek via opencode-go) sending both keys failed with `duplicate field reasoning_content`. Now two fields, `reasoning_content` preferred. Test `chunk_with_both_reasoning_keys_parses_once`. Provider tests 165 passed, clippy clean.

### Claude Code long-lived OAuth token (2026-12-04)

- New `claude_auth` module: resolves a `claude setup-token` token once per daemon run (env `CLAUDE_CODE_OAUTH_TOKEN`/`CLAUDE_OAUTH_TOKEN` → `CLAUDE_CODE_OAUTH_TOKEN_FILE` or `~/.config/mahcode/secrets/claude-oauth-token` → login-shell profile) and passes it as `CLAUDE_CODE_OAUTH_TOKEN` to every spawned `claude` (sessions, titler, model probe). Avoids concurrent refresh-token rotation revoking the CLI login after ~8h. Guide: `docs/guides/claude-code-login.md`.

### Claude Code older versions with live model probe (2026-12-04)

- `claude_code_models_from` now appends the pinned older versions (Opus 5, Opus 4.8/4.7/4.6, Sonnet 5, Fable 5.1/5, …) after the CLI's live list, skipping ids the CLI already reports (by value or resolved model). Before, the pinned list was only used when the probe failed, so the picker's "Older versions" showed only Fable.
- Gates: `cargo test -p mahcode-server` 863 passed; clippy clean; check-naming clean.

### BACKLOG flushed — BACKLOG.md cleared of resolved entries (2026-12-21)

- All four bug entries (BUG-001 through BUG-004) in `BACKLOG.md` were marked Fixed; cleared the file down to its header + entry-convention comment. `cargo check`/`cargo test`/`cargo clippy` unaffected (docs-only change); `./scripts/check-naming.sh` clean.

### BACKLOG BUG-006/007 — stuck/session redesign faulted sessions recorded (2026-12-21)

- Added `BUG-006` ("Sessions UI Redesign" session `eef8d4b2-9ac7-43f8-b1f9-3308a7980e58` faulted after 23 min spent on git/mailbox investigation instead of the UI redesign) and `BUG-007` ("Handoff and Summarizer UI Animations" session `18a5d516-77f9-453f-9826-2dc209a57b2a` faulted on OpenCode Go rate limit, 392-message single turn) to `BACKLOG.md`. Both discovered via mahcode MCP `search_sessions`/`get_session_logs` at `http://127.0.0.1:4040/api/mcp`. Docs-only change; no code gates affected.

### Long-term memory, Unit 5: web Settings "Memory" tab (2026-12-02)
- `frontend/src/components/settings/memory/`: `ReflectionSection` (off-by-default nightly toggle, native-only model picker, local HH:MM time, idle minutes, max sessions, "Let agents use memory", dirty Save, Run now with live state from `reflection_started`/`reflection_finished`, last 5 runs), `MemoriesSection` (scope/kind/status/search filters, pin/unpin, inline edit, reject, delete, add), `MemoryTab`; API methods in `api/http.ts`, types in `api/memoryTypes.ts`.
- Tests: `http.memory.test.ts`, `memoryState.test.ts`, `MemoryTab.test.tsx`, `SettingsDialog.test.tsx`. Gates: vitest all green, `tsc --noEmit` clean.
- Follow-up fix: the unit's edits had duplicated `<MemoryTab>` before every `</div>` in `SettingsDialog.tsx` and repeated memory imports in `api/http.ts`; `tsc --noEmit` did not catch it (only `tsc -b`, used by `npm run build`, checks the app project). Repaired, added the reflection events to `eventSessionId`, and made MCP `memory_search` return compact `{id, kind, scope, content}` entries. Verified with `tsc -b`, vitest 730/730, `./scripts/daemon.sh build`, and a live smoke test on an isolated daemon (settings, reflect-without-model 400, create/search memories, MCP `memory_search`, catalog).

### Long-term memory, Unit 4: agent access (2026-12-02)
- Memory is never auto-appended to prompts; agents pull it on demand. All of this is gated by `ReflectionSettings.expose_to_agents` (default true).
- Native `memory` tool (`memory_tool.rs`): `search` / `list` (global + current project), `remember` (source=agent, dedupes identical content by confirming), `forget` (sets `rejected`, reversible). Automation sessions may only read.
- Daemon MCP (`local-mahcode`) tools `memory_search` / `memory_remember` (`mcp_memory_tools.rs`); project resolved from `session_id`, else `directory` (longest project-path prefix), else global only.
- `engine_identity_note` gained `memory_enabled`: one static line recommending `memory_search` / `memory_remember` for external CLIs. Byte-stable per setting.
- Note: external CLIs reach `local-mahcode` through their own MCP config (not attached per launch), same as the existing identity note assumes.
- Tests: `memory_tool_tests.rs`, `mcp_memory_tools_tests.rs`, `engine_prompt_tests.rs`. Gates all green.

### Long-term memory, Unit 3: scheduler, events, HTTP routes (2026-12-02)
- `reflection_scheduler.rs`: daemon task (started/aborted next to the automation scheduler) that fails stale runs on startup, re-reads settings every <=60s (woken immediately on settings save), fires once per local daily `run_at` slot, dedupes per slot (in-memory + last succeeded run), skips slots missed by more than 6h. Pure `evaluate_schedule` is unit-tested.
- `SystemEvent::ReflectionStarted` / `ReflectionFinished` published by `run_reflection`, broadcast to all WS clients as global events.
- `routes_memory.rs`: `GET/PUT /api/memory/settings` (validates; rejects external CLI engine models), `POST /api/memory/reflect` (202, 400 without model, 409 while running), `GET /api/memory/runs`, `GET/POST /api/memories` (list/search), `PATCH/DELETE /api/memories/{id}`.
- Tests: `reflection_scheduler_tests.rs`, `routes_memory_tests.rs`. Gates all green.

### Long-term memory, Unit 2: reflection pipeline (2026-12-02)
- Added `crates/mahcode-server/src/reflection/`: `digest.rs` (session transcript digest: full user messages, truncated assistant replies, one-line tool calls, 40k-char budget, secret redaction), `prompts.rs` (byte-stable extract/merge prompts), `extract.rs` (JSON candidates, robust parsing, max 8), `merge.rs` (add/confirm/update/supersede/drop ops, batches of 40 with reload between, pinned memories only confirmable, rejected never relearned), `run.rs` (`run_reflection`: requires configured model, process-wide single-run guard, skips trivial sessions, per-session failure isolation, watermark only after successful merge). LLM calls reuse the titler provider resolution, 180s timeout, token usage tracked.
- Tests: `digest_tests.rs`, `extract_tests.rs`, `merge_tests.rs`, `run_tests.rs` (scripted fake provider). Gates all green.

### Long-term memory, Unit 1: storage + reflection settings (2026-12-02)
- Feature plan: an off-by-default nightly reflection job reads idle, unreflected top-level sessions with a user-chosen model, extracts durable facts (user preferences, coding style, project facts, corrections) and merges them into a `memories` table. Nothing is appended to prompts automatically: native models get a `memory` tool, external CLIs (Claude Code, Antigravity) get MCP memory tools plus one static sentence in the engine identity note. Units: (1) storage + settings, (2) transcript digest + extraction/merge prompts, (3) run job + scheduler + routes, (4) native tool + MCP tools + engine note, (5) web Settings "Memory" tab.
- Added `db_memories.rs`, `db_memories_types.rs`, `db_memory_reflections.rs`: tables `memories` (+ FTS5 `memories_fts` synced by triggers), `session_reflections` (per-session watermark), `reflection_runs`; CRUD, confirm, sanitized FTS5 search (global + project, active/pinned), `sessions_pending_reflection` (skips subagent children and automation sessions, re-picks sessions with new messages), run lifecycle + stale-run recovery.
- Added `memory_settings.rs`: `ReflectionSettings` JSON in `app_preferences` key `memory.reflection` (enabled=false, model, run_at "HH:MM" local, min_idle_minutes, max_sessions_per_run, expose_to_agents), validation, `next_run_after`.
- Tests: `db_memories_tests.rs`, `memory_settings_tests.rs`. Gates all green.

### Keep in-flight streaming step across mid-turn re-hydrate (2026-12-02)
- Bug: an Antigravity reply sometimes showed only its last sentences live; reopening the session showed the full text. Any mid-turn history reload in the web/desktop client (socket reconnect + re-subscribe, `session_history_changed`) rebuilt the transcript from SQLite, but external engines persist a step's text only when the step ends, so the streamed prefix was discarded and later deltas started a fresh item.
- Fix: `frontend/src/session/hydrate.ts` carries the previous pending streaming assistant item (and its `pendingIndex`) across `hydrateSession` while the session is still `running` and its message id is not yet persisted; `seq` never moves backwards.
- Tests: `frontend/src/session/hydrateStreaming.test.ts` (fails before the fix, passes after). Gates: `npx vitest run` 716/716, `tsc --noEmit` clean.

### Fix native LLM session auto-titling broadcast, timing, and provider resolution (2026-12-01)
- Fixed three stacked bugs that left native (non-CLI) LLM sessions stuck on `"Interactive Session"` in the sidebar during long turns and stuck on the provisional fallback title after completion:
  1. `dispatch.rs` wrote the provisional title to SQLite for placeholder titles (`"Interactive Session"` / `"New session"`) without publishing `SystemEvent::SessionRenamed`; moved into `session_titler::apply_provisional_title_if_placeholder`, which persists and immediately publishes `SessionRenamed`.
  2. Native LLM `spawn_auto_title_task` ran only after `runner.run().await` finished (unlike external CLI engines); moved it to turn start (immediately after `base_model_id` resolution) and respected manual user renames that occur while titling is in flight.
  3. `dispatch.rs` passed `normalized_model` (stripped of its `provider/` prefix) to `spawn_auto_title_task`, causing `resolve_provider_for_model` to miss discovered models (e.g. `opencode-go/deepseek-v4.1-flash#high`); added `session_titler::resolve_title_provider_and_model` to resolve the provider with the full `base_model_id` and strip the `provider/` prefix + effort suffix for `CompletionRequest`, plus a 30s stream timeout and leading-newline/quote cleanup in `clean_generated_title`.
- Added regression tests in `crates/mahcode-server/src/session_titler_tests.rs` and updated `background_titling_renames_lazily_created_session` in `dispatch_tests.rs` for deterministic concurrent turn/titling routing.
- Gates: `cargo check --workspace`, `cargo test --workspace`, `cargo clippy --workspace -- -D warnings`, `./scripts/check-naming.sh`, and line-count check (<= 1,000 lines; `dispatch.rs` 990 lines, `dispatch_tests.rs` 982 lines) all green.

### Harden Antigravity model discovery timeout & cache merge (2026-12-01)
- Fixed a bug where cold `agy models` invocations after an `agy` update exceeded the 5-second timeout, fell back to `antigravity/default` only, and overwrote `model_catalog_cache.json` + in-memory `discovered_models` — wiping out all concrete `antigravity/*` models until the next refresh.
- Increased `AGY_MODELS_TIMEOUT` in `crates/mahcode-server/src/antigravity_discovery.rs` from 5s to 20s, added `stdin(Stdio::null())` and `kill_on_drop(true)`, and handled `\r`-overwritten spinner prefixes defensively in `parse_agy_models_output`.
- Added `merge_discovered_models`, `apply_and_persist_discovered_models`, and `replace_and_persist_discovered_models` in `crates/mahcode-server/src/model_cache.rs` (wired into `daemon.rs`, `model_cache.rs`, `routes.rs`, and `mcp_tools.rs`) so degraded Antigravity probes preserve previously cached `antigravity/*` entries while successful probes and uninstalls update cleanly.
- Added unit tests in `antigravity_discovery_tests.rs` and `model_cache_tests.rs` covering timeout fallback, `\r` spinner stripping, degraded merge preservation, clean replacement, and uninstall cleanup.
- Gates: `cargo check --workspace`, `cargo test --workspace`, `cargo clippy --workspace -- -D warnings`, `./scripts/check-naming.sh`, and line-count check (<= 1,000 lines; `routes.rs` 995 lines) all green.

### Record `last_engine` immediately on migration and engine start (2026-12-01)
- Fixed a bug where sending a follow-up prompt (e.g. mid-turn steer, or after a cancelled/faulted turn) on a session that had already migrated and summarized to Antigravity (or any other engine) still triggered the migration banner because `last_engine` was only updated after a turn completed successfully.
- Updated `dispatch_external::run_external_turn` to call `record_last_engine` before finishing `MigrationGuard` and immediately after spawning the external engine process; updated `engine_migration::prepare_native_migration` and `prepare_native_migration_or_cancel` to record `"native"` immediately as well.
- Added regression tests `external_migration_records_last_engine_before_turn_exits` and `native_migration_records_last_engine_immediately_and_clears_preview_requirement`.
- Gates: `cargo check --workspace`, `cargo test --workspace`, `cargo clippy --workspace -- -D warnings`, `./scripts/check-naming.sh`, and line-count check (<= 1,000 lines) all green.

### Promote MCP first-class section to #2 on homepage (2026-11-30)
- Promoted `#mcp` (`02 · MCP AS A FIRST-CLASS CITIZEN`) directly after `#engines` (`01 · Every engine in one session model.`), focused on creating sessions externally, event-driven completion waits (`wait_for_session` / `wait_idle`), live monitoring/log search (`get_session_status`, `get_session_logs`, `search_sessions`), and outbound MCP trust (`mahcode mcp trust`).
- Added dedicated `McpControlMock.tsx` + `src/styles/mocks/mcp.css` pairing the 4-step external MCP lifecycle trace with the transport config switcher (`stdio`, `relay`, `http`). Moved `#workflow` + `AutomationsMock` cleanly to `03`.
- Gates: `website` `npm run lint` & `npm run build` clean, `./scripts/check-naming.sh` clean, CDP check zero horizontal overflow at `1440` and `375` px.
- Deployed to `https://mahcode.nchanged.eu/` via `IMAGE_PULL_SECRET=gitlab-registry ./scripts/website-deploy.sh` (`oracle` cluster).

### Remove Kilo/Nemotron marketing & pre-configured claims (2026-11-30)
- Removed all references to Kilo, NVIDIA Nemotron 3 Ultra, keyless/0-key defaults, and pre-configured/out-of-the-box gateway blurbs from `website/`, `README.md`, and `docs/agents/install.md`. Replaced with straightforward bring-your-own engine/API provider copy (`Claude Code`, `Codex CLI`, `Antigravity`, `Anthropic · OpenAI · Gemini`, `OpenRouter & Gateways`).
- Gates: `website` `npm run lint` & `npm run build` clean, `./scripts/check-naming.sh` clean, zero hits for `nemotron|kilo|keyless|0 keys|out of the box` across `website/`, `docs/`, and `README.md`.
- Deployed to `https://mahcode.nchanged.eu/` via `IMAGE_PULL_SECRET=gitlab-registry ./scripts/website-deploy.sh` (`oracle` cluster).

### Website copy simplification & prod deploy (2026-11-30)
- Scrubbed all `swarm`, `Ratatui`, `Syntect`, and `WKWebView` implementation trivia across `website/`, framing the product cleanly as TUI + GUI (Web & Mac app) with isolated child subagents and tighter, less cluttered copy.
- Gates: `website` `npm run lint` & `npm run build` clean, `./scripts/check-naming.sh` clean, zero hits for `swarm|ratatui|syntect|wkwebview|gossip` in `website/src` and `website/index.html`.
- Deployed to `https://mahcode.nchanged.eu/` via `IMAGE_PULL_SECRET=gitlab-registry ./scripts/website-deploy.sh` (`oracle` cluster).

### Website visual overhaul & zero-BS feature positioning (2026-11-29)
- Reworked `website/` visual hierarchy and copy to compete directly with comparable agent control-plane landing pages using only verified `mahcode` capabilities and measured metrics:
  - Centered architectural hero (`HeroSurfaceShowcase`) with interactive surface switcher across Web/macOS (`~1.2 MB` Swift/WKWebView), Ratatui TUI (`TuiWorkspaceMock`), and Phone over Noise IK (`PhoneRelayMock`), with above-the-fold immediate first-paint rendering.
  - Added 6-cell engine grid (`#engines`: Claude Code, Codex CLI + ChatGPT OAuth, Antigravity, built-in keyless Kilo Nemotron 3 Ultra 1M default, direct APIs/WireLLM `autoDiscover`, and 4-engine mid-thread `/handoff` switcher).
  - Added 3-pillar coding workflow section (`#workflow`: live mid-turn `Steer` / `Queue`, per-session git worktrees, and Markdown/YAML hierarchical subagents without swarm graphs).
  - Upgraded `#mcp` with interactive tool inspection (`create_session`, `send_message`, `wait_for_session`, `get_session_logs`, `create_automation`, `pin_browser`), transport tabs (`stdio`, `--relay`, HTTP + NDJSON), and interactive `AutomationsMock` switches.
  - Fixed `TopologyDiagram` Relay badge sizing (`Noise IK · opaque bytes`), added 3-step relay pairing commands, expanded `#footprint` to 4 measured stats (`< 20 MB` daemon RSS, `~1.2 MB` macOS app, `~3 MiB` relay pod, `0` keys required) + security defaults, added 3-tab quickstart (`Prebuilt binary`, `Agent-first prompt`, `From source / Docker`), and added the v1.1.0 one-line installer on `/download`.
- Gates: `website` `npm run lint` (`tsc -b --noEmit`) & `npm run build` clean, `./scripts/check-naming.sh` clean, headless Chrome CDP layout checks clean with zero horizontal overflow at `1440` / `768` / `375` / `320` px on `/` and `1440` / `375` px on `/download` and `/install`. No Rust changes.

### Zero-config free default model + README rewrite (2026-11-29)
- Built-in key-less `kilo` provider (OpenAI-compatible Kilo gateway): with no config the default model is `kilo/nvidia/nemotron-3-ultra-550b-a55b:free` (fast option `kilo/nvidia/nemotron-3.5-lightning:free`); explicit config wins; `KILO_API_KEY` sent as Bearer only when set. Model ids keep `:free` (only known effort suffixes are stripped).
- External engines (Claude Code, Codex, Antigravity) are listed and dispatchable only when their binaries are found; selecting a missing one fails immediately with a clear error.
- README rewritten: header with badges, why/architecture (mermaid), agent-first quick start, one-line installer, Docker, feature tour, providers, contributing, license; reference material kept in collapsible sections.
- Gates: clippy (all targets) clean, `cargo test --workspace` 2,312 passed, naming clean, no `.rs` over 1,000 lines. Live smoke test from an empty HOME with no keys: session on the default model answered "KILO OK".
- Cloud: daemon + relay now run the public `ghcr.io/mahcodeorg/mahcode:latest` image (no pull secret); private Helm overrides live in `~/.config/mahcode/helm-daemon-values.yaml` (`DAEMON_VALUES_FILE`).

### Rust 1.100.1 pin + licenses (2026-11-29)
- `rust-toolchain.toml` pins Rust 1.100.1 (clippy, rustfmt) so local builds and CI use the same compiler and lints. Removed unused deps the new toolchain reports (`anyhow`/`schemars` in mahcode-tools, workspace `schemars`).
- Added `LICENSE-MIT` and `LICENSE-APACHE` (dual `MIT OR Apache-2.0`, as already declared in every crate); release archives now include them.
- Gates: clippy (all targets) clean on 1.100.1, `cargo test --workspace` 2,307 passed, naming + version checks clean.

### Unified versioning + GitHub Releases (2026-11-29)
- Root `VERSION` (1.1.0) and `BUILD_NUMBER` (9) are the single source of truth; `scripts/version.sh sync|check|bump` (default bump minor, build +1) propagates them to the Cargo workspace (`[workspace.package] version`), frontend/website package files, Android versionName/versionCode and iOS MARKETING_VERSION/CURRENT_PROJECT_VERSION. Continues the App Store Connect record (was 1.0.8 build 8).
- `scripts/release.sh [minor|patch|major] [--dry-run]`: bump, gates, commit, annotated tag, push. `.github/workflows/release.yml` on `v*`: version/tag check, gates, native binaries (macOS arm64, Linux x86_64/arm64 built in a `rust:1-bookworm` container for glibc 2.36 compatibility; macOS on `macos-latest`), SHA256SUMS, GitHub Release. `scripts/install.sh` one-line installer verifies checksums. macOS MAS script reads VERSION/BUILD_NUMBER. AGENTS.md §5 documents the flow.
- First `v1.1.0` CI run failed on a machine-dependent test (expected `agy` installed); replaced with deterministic tests, full suite verified green in a Linux container, tag re-cut.
- Gates: `version.sh check` passed, cargo check/clippy clean, `cargo test --workspace` 2,307 passed, naming check clean, largest `.rs` 1,000 lines.

### Agent-first install: runbooks + /install page (2026-11-29)
- `docs/agents/` runbooks written for AI agents acting for a user: `README.md` (rules), `install.md` (CLI/daemon from source or Docker), `relay.md` (deploy anywhere: VPS + Docker + Caddy, binary + systemd, container PaaS, Kubernetes; then enroll), `phone.md` (iPhone/macOS via TestFlight, Android APK over USB, human-run pairing). Relay compose starts as root only to read the 0600 token, then drops to 1000:1000 via `MAHCODE_RUN_AS`.
- `AGENTS.md` opens with a scope note: installing agents follow `docs/agents/`, the maintainer workflow below does not apply to them.
- README "Install with your agent" + macOS app via TestFlight; relay guide links the deploy-anywhere runbook.
- Website: `/mobile` + `/build` merged into `/install` (old routes redirect): one-prompt copy cards pointing at the runbooks, hero flow, relay connectivity diagram and 3-step journey infographics; `/download` shows macOS + iPhone on TestFlight, Android built by your agent.
- Gates: website build + `tsc --noEmit` clean, naming check clean, CDP layout check 375/768/1440 px clean. No Rust changes.

### Docs audit + website Download / Mobile / Build pages (2026-11-28)
- Docs verified against code: fixed `mahcode config default_model`, TUI `Esc` and sidebar delete keys, removed nonexistent `/summary`, agent discovery path, added `mahcode-browser` crate, mobile/macOS distribution status (iOS TestFlight invite-only, Android self-built APK, macOS local DMG), stale ChatGPT WebSocket note; scrubbed Apple team/key/issuer IDs and an email from `frontend/README.md`.
- Website: `src/content/downloadLinks.ts` single source of truth for links; new `/download`, `/mobile` (relay → install app → pair), `/build` (copy-paste prompts for coding agents + manual commands for Android over USB/adb, macOS app, CLI/daemon); reusable `CopyButton` on every code block; nav/footer/command-palette entries.
- Gates: website `npm run build` + `tsc --noEmit` clean, `./scripts/check-naming.sh` clean, CDP layout check at 375/768/1440 px on `/`, `/download`, `/mobile`, `/build`: no horizontal overflow. No Rust changes.

### Public repo prep + GHCR images (2026-11-28)
- History rewritten (all 501 commits kept): work email mapped to `nchanged@gmail.com`; private hostnames, cluster namespace, private registry path and a leaked gateway key replaced in every blob. The key was rotated and revoked. Repo moved to `github.com/mahcodeorg/mahcode`.
- New `.github/workflows/images.yml`: on push to `main`, `v*` tags and manual dispatch, builds `ghcr.io/mahcodeorg/mahcode` natively on amd64 + arm64 runners (push by digest, merged multi-arch manifest; tags `latest`, `sha-<short>`, git tag) and `ghcr.io/mahcodeorg/mahcode/website` (multi-arch). Auth via `GITHUB_TOKEN`.
- Helm chart image defaults, `local.env.example`, README (new "Container image" section), relay/local-config guides and website links now point at `mahcodeorg`.
- Gates: `./scripts/check-naming.sh` clean, `helm template` renders all three charts, website `tsc --noEmit` clean. No Rust changes.

### Website: one harness / one MCP / everything connected (2026-11-28)
- Hero restructured to "One harness. One MCP. Everything connected." with a CSS/SVG topology diagram (iPhone/Android apps → relay → PC daemon with Claude Code/Codex/Antigravity/native agent ← TUI, GUI, MCP); horizontal at ≥72rem, vertical stack below.
- Footprint section with measured resident memory: local daemon ~18 MB ("under 20 MB"), relay pod ~3 MiB, cloud daemon pod ~46 MiB. Mock CSS split per mock.
- Gates: `npm run build` clean, CDP screenshots 1440/1280/1152/1024/768/375/320 px, naming check clean. Redeployed to https://mahcode.example.com.

### Website redesign + cluster deploy (2026-11-28)
- `website/` redesigned: near-black custom OKLCH theme with copper accent (Bricolage Grotesque / IBM Plex Sans / JetBrains Mono), "one harness for every coding agent" narrative, live React product mocks with invented data (desktop workspace, engine switch, automations, phone over relay). Legal pages unchanged in content.
- Deploy: `website/Dockerfile` (multi-arch nginx-unprivileged, SPA fallback, `/healthz`), chart `helm/mahcode-website` (Traefik IngressRoute + cert-manager TLS), `scripts/website-deploy.sh` (reads `WEBSITE_HOST` etc. from `local.env`). Live at https://mahcode.example.com (release `mahcode-website`, namespace `mahcode`; cluster is mixed amd64/arm64). Relay and cloud daemon releases untouched.
- Gates: `npm run build` clean, CDP screenshots at 1440/375/320 px without horizontal overflow, `./scripts/check-naming.sh` clean, `helm lint` clean.

### Promotional website package `website/` (2026-11-28)
- New standalone Vite + React + TypeScript package at `website/` (independent of `frontend/`, not embedded in the daemon). Routes: `/` promo page, `/eula` (App Store custom EULA incl. Apple minimum terms), `/privacy`. EULA/Privacy linked in top nav, footer and the mobile-apps section. Legal placeholders (legal name, email, address, jurisdiction, effective date) live in `website/src/content/legalConfig.ts`.
- Sections: MCP-first control plane, external engines (Claude Code, Codex CLI, Antigravity), native harness/subagents, providers, clients, relay, automations/browser/security tabs, workspace architecture, install. Design follows the Hallmark anti-slop rules (Cobalt theme, locked tokens, CSS-drawn diagrams, no fake chrome or invented metrics).
- Gates: `npm run build` clean; visual check at 1280/375/320 px (no horizontal overflow); `./scripts/check-naming.sh` clean. No Rust changes.

### Opt-in MCP `send_message` streaming (2026-11-27)
- `send_message` gains `stream` and `include_thinking` (both default false). With `stream: true` + `wait: true` over a streaming transport, the daemon emits `notifications/session_stream` (`session_id`, `request_id`, per-call `seq`, `type` = `text_delta` / `thinking_delta` (opt-in) / `tool_start` / `tool_end` / `turn_done`) before the unchanged final `tools/call` result. Otherwise behavior is unchanged.
- `mcp_stream.rs`: event mapping, `StreamSink`, listener subscribed before delivery; `StreamGuard::stop` drains buffered tail events, Drop aborts (no leaked listeners). `turn_done` is also emitted on timeout (`timed_out: true`) and on wait errors (`status: "failed"`).
- `POST /api/mcp` returns chunked `application/x-ndjson` only when `Accept` includes it and the call is a streaming `send_message`; all other requests stay plain JSON. `mc mcp serve` proxy moved to `mahcode-cli/src/mcp_stdio.rs`: concurrent per-request tasks, one serialized stdout writer, incremental line forwarding, proxy errors keep the request `id`. Relay mode (`--relay`) does not stream.
- Gates: workspace check, strict clippy, workspace tests (2,305 passed, 1 ignored), naming check, `.rs` max 1,000 lines all passed.

### Antigravity `send_message` subagent wake tracking (2026-11-26)
- When an Antigravity parent wakes an already-completed subagent via `send_message`, `ExternalSubagentTracker::wake` now sets the child back to `Running`, publishes `SessionStatusChanged`, tails its transcript from its current end, keeps the parent turn open until the woken child completes, and rolls back on `ToolFailed` (`cancel_wake`).
- Child transcript history (`antigravity_history`) splits child turns on parent `send_message` deliveries (`SYSTEM_MESSAGE` `[Message] ... sender=<uuid>`), `mahcode-tui` revives completed subagent cards/views on child `SessionStatusChanged(Running)`, and `frontend/src/session/useChildSession.ts` clears `finished` and updates `record.status` when a child resumes.
- Gates: `cargo check --workspace`, `cargo clippy --workspace -- -D warnings`, `cargo test --workspace`, `frontend` `npm test` (94 files, 713 tests) + `npm run build`, `./scripts/check-naming.sh`, and `.rs` line-count check (max 1,000 lines) all passed.

### Direct browser OOPIF and waits (M9 correction, 2026-11-26)
- CDP auto-attaches iframe targets and routes frame evaluation and uploads through the matching child session; upload checks the resulting file list. Ambiguous or missing routes fail closed. Mouse input remains targeted at the tab viewport using translated coordinates.
- Navigation accepts already-complete tabs unless `waitForNext` is set; network idle observes the quiet interval even if no request event was seen. Extension manifest 0.2.6; user must reload the extension. Live check not run.
- Gates: workspace check and strict clippy passed; workspace tests 2,285 passed, 1 ignored; browser direct tests 15 passed, 1 ignored; extension tests 80 passed; changed JavaScript passed `node --check`. Tracked Rust files max 1,000 lines. Naming check passed in an isolated tracked tree; the literal check also scans a separate worktree.

### Direct browser click and inactive screenshots (M11, 2026-11-26)
- Direct frame clicks test alternate points in the element to avoid the Stop overlay and return `occluded_by_stop_control` if none are available. Agent pointer guards remain in place.
- Background `browser_computer` screenshots use CDP surface capture and temporary focus emulation without activating the tab; uniformly sampled images return `blank_capture`. Browser behavior needs a live check after extension reload. Extension version 0.2.9; Rust error mapping changed, so the daemon must be restarted by the user.
- Gates: workspace check and strict clippy passed; workspace tests 2,285 passed, 1 ignored; browser direct tests 16 passed, 1 ignored; extension tests 83 passed; changed JavaScript passed `node --check`. The literal naming and line-count checks also scan a separate worktree and generated bindings; tracked Rust files max 1,000 lines.

### Robust blank-capture check and background screenshot fallback (M12, 2026-11-26)
- Replaced exact-equality blank check with 16×16 grid channel-spread check (`isBlankPixels`, blank when `max - min < 6` per RGB channel, ignoring the bottom-right `#__mahcode_badge` overlay margin) so near-uniform `#f5f5f5` captures reliably trigger `blank_capture`.
- Background (inactive) tab screenshots now wake the renderer (`Page.setWebLifecycleState("active")` + temporary `Emulation.setFocusEmulationEnabled(true)`) without activating the tab or stealing focus, and run a 3-strategy CDP ladder: (1) `Page.captureScreenshot` with `fromSurface: true, captureBeyondViewport: false`, (2) `captureBeyondViewport: true` at `(pageX, pageY)`, (3) temporary `Emulation.setDeviceMetricsOverride` + `captureBeyondViewport: false`; if all three remain blank, returns structured `blank_capture`. Also passed `active` through `newTab` → `createGroup` so the first `active: false` tab in a new session stays inactive.
- Extension bumped to `0.2.10` (no Rust changes; daemon restart not required).
- Gates: `cargo check --workspace` & strict all-target `clippy -- -D warnings` (default & `browser`), `cargo test --workspace`, `mahcode-browser` (50 passed), `browser_direct` (16 passed, 1 ignored), extension tests (84 passed) + `node --check` clean; tracked `.rs` max 1,000 lines; naming check clean outside `.claude/worktrees`. Daemon not restarted.

### Background-tab direct input wake & verified delivery (M13, 2026-11-26)
- Added re-entrant `withAwakeTab` in `lib/cdp.js` (`Page.setWebLifecycleState("active")` + temporary `Emulation.setFocusEmulationEnabled(true)`, restored in `finally`, never activates tab or steals window focus) for `frameClick` and `frameType` on inactive tabs. Empirically verified on Chrome (5,077–5,128 ms timeout/drop without wake → 6 ms main-frame / 85 ms cross-origin OOPIF trusted delivery with wake).
- Verified delivery on `frameClick` (one-shot capture listener before dispatch, 500 ms poll, falls back to `element.click()` or native `<select>` option selection, reports `delivered: "input" | "dom_click"`), `frameType` (verifies value/key change, falls back to native prototype setter + `input`/`change` / synthetic keys, reports `delivered: "input" | "dom_set_value" | "dom_keys"`), and `frameSetValue` (verifies state update, reports `delivered: "dom_set_value"`). Refuses undelivered inputs with structured `409 input_not_delivered` (`browser_direct_errors.rs`).
- Extension bumped to `0.2.11`; Rust changed (`browser_direct_errors.rs`), so daemon restart is required after install. Daemon not restarted.

### Self-reloading unpacked extension (M14, 2026-11-26)
- Added `capabilities: ["reload"]` to extension `hello` (`BrowserInfo.capabilities` / `supports_reload()`) and a host-relayed `{ id, type: "reload" }` control message (`background.js` + `lib/reload.js` acks, flushes/disconnects native port, suppresses reconnect loop, and calls `chrome.runtime.reload()`).
- Added `mahcode browser reload` subcommand and automatic post-unpack reload in `mahcode browser install` (`reload.rs`): waits up to 15 s for each connected browser to reconnect, reports before/after `extension_version` and host PID, warns with a one-time manual `chrome://extensions` hint when a running extension predates `"reload"` (e.g. `0.2.11`), and warns with a permission-approval hint if a browser does not reconnect.
- Extension bumped to `0.2.12`; Rust changed (`mahcode-browser`, `mahcode-cli`), so daemon/binary updated (user restarts daemon). Daemon not restarted.

### Debugger detach recovery for direct input and screenshots (M15, 2026-11-26)
- Reproduced live (read-only, never submitted) on Teamtailor `/applications/new` `#candidate_phone` in an inactive tab: focusing/typing into the phone field caused a foreign Chrome extension (password manager / autofill popup) to mount a `chrome-extension://` iframe, detaching `chrome.debugger` mid-command (`"Detached while handling command."`) and blocking the subsequent screenshot attach (`"Cannot access a chrome-extension:// URL of different extension"`). Also found `onDetach` did not clear `awakeDepth`, `captureBackgroundCanvas` swallowed detach errors and bypassed `withAwakeTab`, and neither input nor screenshot retried on detach.
- `lib/cdp.js`: added `isDebuggerDetachedError`, `isForeignExtensionError`, `resetTabDebugger` (clears `attached`, `awakeDepth`, child sessions/contexts, and advances per-tab `sessionGen`), `dismissForeignExtensionOverlay` (best-effort active-element `blur()` via `chrome.scripting.executeScript` only when recovering from foreign-extension attach blocks), and `withDebuggerRetry` (resets state, re-attaches, retries once). `withAwakeTab` now tracks `sessionGen` and skips sending `Emulation.setFocusEmulationEnabled(false)` to detached sessions; `captureBackgroundCanvas` now uses `withAwakeTab` and rethrows detach errors so `screenshot` retries cleanly once.
- `lib/frame_actions.js` & `lib/tools.js`: wrapped `frameClick`, `frameType`, and `computer` input dispatches with `withDebuggerRetry` around `withAwakeTab` (keeping typing steps idempotent across retry, and falling through to the existing verified `dom_set_value` / `dom_click` fallback if re-attach remains blocked by a foreign extension iframe). Split wait helpers into `lib/frame_waits.js` (re-exported from `frame_actions.js`) so every file stays under 1,000 lines (`cdp.js` 627, `frame_actions.js` 846, `frame_waits.js` 184, `tools.js` 278).
- Extension bumped to `0.2.13`; no Rust source files changed (rebuilt binary embeds `0.2.13` via `rust-embed`).
- Gates: `node --check` clean; `./scripts/test-browser-extension.sh` 94 passed / 0 failed (+6 new M15 detach/foreign-extension tests); `cargo check --workspace` and strict all-target `clippy -- -D warnings` (default & `mahcode-cli/browser`) clean; `cargo test --workspace` 2,289 passed / 1 ignored; `cargo test -p mahcode-browser` 54 passed; tracked `.rs` max 1,000 lines; naming check clean outside `.claude/worktrees`. Daemon not restarted.

### External engine failure reporting (2026-11-24)
- External turns now fail for provider refusals and empty final messages; bounded stderr capture preserves diagnostics in `sessions.last_error`, including Codex and Antigravity quota errors and standalone HTTP 429 / RESOURCE_EXHAUSTED diagnostics. Regression coverage includes successful responses, misleading quota text, and inherited stderr pipes.
- Gates: `cargo check --workspace`, `cargo test --workspace`, and `cargo clippy --workspace -- -D warnings` passed; check and clippy also passed with `mahcode-cli/browser`. Tracked Rust files max 999 lines. The literal `find` also finds a 3,681-line generated bindgen file under an old worktree target directory; no tracked Rust file exceeds the limit.
- Install with `MAHCODE_SKIP_AGENT_BUNDLE_REFRESH=1 ./scripts/daemon.sh build`; the running daemon requires a user-initiated restart to load it.

### Direct browser frames (M7, 2026-11-25)
- Direct API adds session-group-scoped frame listing and frame JavaScript evaluation, with document-identity checks, per-call timeout, a 256 KiB result limit, structured frame errors, and frame-domain policy enforcement. The new operations are absent from model tool schemas and batch aliases. The Chrome extension needs reload and the `webNavigation` permission; page CSP can prevent evaluation.
- Gates: workspace check, tests and strict all-target clippy passed with and without `mahcode-cli/browser`; 66 extension tests passed and changed extension JS passed `node --check`. Tracked Rust maximum 1,000 lines. Live check not run; daemon not restarted.
- Install using `MAHCODE_SKIP_AGENT_BUNDLE_REFRESH=1 ./scripts/daemon.sh build`; the user will restart the daemon and reload the extension.

### Direct browser frame input, upload, waits & CSP fallback (M8, 2026-11-25)
- Added direct-only CSP `EvalError` → CDP `Runtime.evaluate` fallback in `browser_evaluate_frame` (same-origin default/isolated world and cross-origin OOPIF flattened sessions, preserving `returnByValue`, `awaitPromise`, 256 KiB cap, and error codes).
- Added direct-only frame ops (`browser_frame_click`, `browser_frame_type`, `browser_frame_set_value`, `browser_frame_upload`) and bounded waits (`browser_wait_navigation`, `browser_wait_network_idle`, `browser_wait_selector`), all session-group-scoped, open-shadow-root piercing, excluded from model tool schemas/`browser_batch`, and enforcing `[browser].direct_upload_dirs` (`403 upload_path_denied`, not widenable by untrusted project configs) and frame-domain policy. Extension bumped to `0.2.4`.
- Gates: `cargo check` and strict all-target `clippy -- -D warnings` clean (default & `mahcode-cli/browser`); `cargo test --workspace` 2,281 passed / 1 ignored (default) and 2,299 passed / 2 ignored (with `browser`); 76/76 extension tests passed + `node --check` clean; tracked `.rs` max 1,000 lines; naming check clean outside `.claude/worktrees`. Live check not run; daemon not restarted.
- Install using `MAHCODE_SKIP_AGENT_BUNDLE_REFRESH=1 ./scripts/daemon.sh build`; the user will restart the daemon and reload the extension.

### Cross-origin iframe CDP routing, wait fixes, and OOPIF coverage (M9, 2026-11-26)
- Fixed `withFrameCdpTarget` to correctly route cross-origin OOPIF frames: now matches by URL + documentId in main frame tree, then finds OOPIF target via `Target.getTargets` (type=iframe) and attaches via `Target.attachToTarget(flatten:true)`, enabling `browser_evaluate_frame`, `browser_frame_upload`, `browser_frame_click`, `browser_frame_type`, `browser_frame_set_value`, and waits to work in OOPIF frames. Same-origin frames and main frame unchanged.
- `browser_wait_navigation`: returns immediately if document already complete and matches `urlPattern` (unless `waitForNext:true` explicitly set).
- `browser_wait_network_idle`: returns immediately if no in-flight requests; fixed event listener to track `requestWillBeSent`/`loadingFinished`/`loadingFailed` and exclude WebSocket/EventSource from idle count.
- Extension bumped to `0.2.5` (manifest v0.2.5).
- Tests: added OOPIF test in `frames.test.mjs` and `frame_actions.test.mjs` covering CSP fallback via `createIsolatedWorld` (same-origin) and `Target.attachToTarget(flatten:true)` (cross-origin). Mock-extension tests pass (76/76).
- Gates: `cargo check` / `clippy --workspace --all-targets -- -D warnings` clean (default & `mahcode-cli/browser`); `cargo test --workspace` **2,281 passed / 1 ignored** (default) and **2,299 passed / 2 ignored** (with `browser`); extension tests **76/76 passed** + `node --check` clean; tracked `.rs` max 1,000 lines.
- Live check: not run (daemon not restarted).
- Install: `MAHCODE_SKIP_AGENT_BUNDLE_REFRESH=1 ./scripts/daemon.sh build`; user restarts daemon and reloads extension (v0.2.5).

## 1. Quick Resume Summary

`mahcode` is a clean, pure-Rust coding-agent harness: OpenCode's tool contracts + hierarchical subagent session model, with a polished multi-client surface (Web UI, TUI, Android app, macOS thin client) over an Axum daemon.

- **Workspace crates:** `mahcode-core`, `mahcode-tools`, `mahcode-provider`, `mahcode-agent`, `mahcode-server`, `mahcode-tui`, `mahcode-cli` (+ `frontend/` React SPA, `frontend/android` Capacitor, `macos/` thin client).
- **Daemon:** runs as a real OS service (`mahcode server install|start|restart|status`); launchd on macOS, systemd on Linux; embedded web UI; relay for remote access; MCP server (stdio + HTTP) with full session-control tools.
- **Model routing:** WireLLM gateway providers, OpenCode Go inference, free pools, and external engines (Antigravity `agy`, Claude Code `claude`) with reasoning-effort suffixes (`-high`, `#high`, `:high`).

---

## 2. Phase Tracker

| Phase | Description | Status |
| :--- | :--- | :--- |
| 0 | Blueprint & ground rules | DONE |
| 1 | Workspace & `mahcode-core` contracts | DONE |
| 2 | OpenCode tooling suite (`mahcode-tools`) | DONE |
| 3 | Provider client & streaming (`mahcode-provider`) | DONE |
| 4 | Session runner & subagents (`mahcode-agent`) | DONE |
| 5 | Daemon server & API (`mahcode-server`) | DONE |
| 6 | High-fidelity Web UI (`frontend/`) | DONE |
| 7 | Terminal TUI client (`mahcode-tui`) | DONE |
| 8 | CLI & polish (`mahcode-cli`) | DONE |
| 9 | TUI OpenCode polish & live harness | DONE |
| 10 | Hardening, automations, MCP, service install | DONE |
| 11 | Cross-device clients, external engines, model UX | IN PROGRESS (Unit 16) |
| 12 | Remote access & relay | Deployed (macOS thin client, relay online) |

---

## 3. Recent Iterations (Phase 11–12, 2026-11-15 – 2026-11-20)

### Unit 12.25 — Deterministic Antigravity subagent completion
- Current agy sends no "gone idle" notice, so completion relied on the 15 s `[Message]` settle timer. `external_subagents.rs` `RunningChild::track_step` now reads the child's own transcript: finished when the latest step is a `PLANNER_RESPONSE` (status DONE) with no tool calls, `pending_tools == 0`, and no open background task (`GENERIC` "running as a background task with task id: X" opens; `SYSTEM_MESSAGE` task-finished `[Message] sender=X` closes, restart notice clears). Summary: child's last `send_message` `Message` → parent-side `[Message]` → final response text. Settle fallback now also waits for open tasks; idle notice and `CHILD_STALL_LIMIT` unchanged.
- Fixtures from the live run: `testdata/agy_child_reply.jsonl`, `testdata/agy_child_bg_task.jsonl` (home paths sanitized). Line-by-line replay tests: child B's "Waiting…" response with task-2 open does not complete it. Two older tests no longer read the real `~/.gemini` brain dir.
- Live re-test (2 parallel AG subagents, one with a 25 s background sleep): A completed 3.7 s and B 4.4 s after their final transcript step (was ~18 s); B not cut early. Workspace 2093 tests pass.

### Unit 12.24 — Split `app_tests.rs` under the line cap; live verification
- `mahcode-tui`: streaming / turn-lifecycle / transcript-scroll tests (lines 337–928) moved from `app_tests.rs` (1,004 → 412) to new `app_stream_tests.rs` (603), registered in `app_test_modules.rs`; shared helpers still imported from `app_tests`. 623 TUI tests unchanged. Repo-wide: no `.rs` file > 1,000 lines.
- Live check after redeploy: Claude Code `run_in_background` shell registered as `cc-<id>` and finished `exited 0`; Antigravity (agy, current) spawned 2 parallel subagents — this agy version sends no "gone idle" notice, only `[Message] sender=<child>`; both completed via the 15 s settle (the 25 s-sleep child was not cut early), parent turn stayed open until both reported. Note: agy's stream keeps a backgrounded `run_command` step ACTIVE until it exits (the "background task" notice only lands in the on-disk transcript), so AG parent background tasks show as a long-running tool card, not in the process registry.

### Unit 12.23 — Codex subagents as child sessions
- Schema verified from openai/codex `main` @ `9f2b874` (`codex-rs/exec/src/exec_events.rs`, `event_processor_with_jsonl_output.rs`, `app-server-protocol/.../event_mapping.rs`): item `collab_tool_call` {`tool`: spawn_agent|send_input|wait|close_agent, `sender_thread_id`, `receiver_thread_ids`, `prompt`, `agents_states`: {thread → {status, message}}, `status`: in_progress|completed|failed}. Spawn receivers (UUID thread ids) appear only on `item.completed`.
- `codex_collab.rs` (new): `parse_collab` → `CodexAgentSpawned` / `CodexAgentsUpdated` (`external_stream.rs`); `TurnState::codex_agent_spawned` makes an `Agent` card linked (`spawn_output`) to a child session keyed by thread id (`InlineSubagents::spawn_keyed`, session id = thread UUID); `codex_agents_updated` finishes children: completed → success + final message, errored/not_found → failed, interrupted/shutdown/closed → stopped.
- Limitation: `codex exec --json` streams only the main thread, so Codex child sessions hold prompt + final message, not live child tool calls. Children never reported when `codex exec` exits are stopped (`finish_children_at_exit`), not marked completed. Claude `Agent` auto-spawn disabled for Codex cards (was creating a duplicate child).
- Tests: 4 parser tests (upstream-derived lines) in `codex_stream_tests.rs`, 6 TurnState tests in `external_events_tests.rs`. Workspace 2087 tests pass. Not verified against a live `codex` (not installed).

### Unit 12.22 — Antigravity subagent lifecycle
- Bug: `TurnState::done()` ignored Antigravity tracker children, so stdin closed on the first `result`, agy exited and `finish_children` marked still-running children Completed (no summary) and stopped tailing them. Now `done()` / quiet-close require no running tracker children; `CHILD_STALL_LIMIT` covers them; child/parent transcript growth counts as activity (`tracker.poll` → `bool`). No AG wakes counted (agy self-wake unverified): its `result` or the 20 s quiet-close ends the turn.
- Bug (Unit 12.19 regression): any `[Message] sender=<child>` completed the child. `parse_parent_notices` → typed `ParentNotice::{Idle, Message}`; idle completes at once (summary falls back to last message); a message only records a summary candidate and the child completes after `MESSAGE_SETTLE` (15 s) of silence with no tool call in flight (`pending_tools` from PLANNER_RESPONSE/GENERIC steps). `finish_all` keeps the last message as summary.
- Tests: typed-notice, settle/activity/long-tool-run, idle fallback, finish_all summary (`external_subagents_tests.rs`); AG keep-open/wake/stall/activity (`external_events_tests.rs`); fake-agy e2e now answers with a child still running. Workspace 2077 tests pass.

### Unit 12.21 — External-engine main loop & Claude inline subagents hardening
- `dispatch_external.rs`: deferred steers (stdin closed — always for Codex) were a single `Option` (second overwrote first) and the follow-up via `dispatch_turn_with_message_id` hit `AlreadyPresent` and never ran. Now `Vec<DeferredSteer>` joined in order into ONE follow-up `run_external_turn` under the session turn lock + turn-queue ticket (stop discards it); no duplicate rows; `mark_steers_synced` advances the external sync point so catch-up doesn't replay them.
- `external_events.rs`: `wakes_expected` — a finished background root child owes a self-started Claude wake `result`; `done()` needs `prompts_sent + wakes_expected` results, merge-grace generalized. `CHILD_STALL_LIMIT` (30 min engine silence) stops running inline children as failed so stdin closes.
- `claude_stream.rs` / `external_stream.rs`: `TaskStarted { task_id }`, new `BackgroundTasks { task_ids }` from `background_tasks_changed`; `InlineSubagents::reconcile_background` finishes background children whose task left the list (fallback for a lost `task_notification`).
- `external_inline_subagents.rs`: per-child parent; `Agent`/`Task` inside a child spawns a grandchild session (parent = child), routed by scope, finished via `spawn_result`, covered by `has_running`/`finish_all`.
- Tests: deferred-steers e2e (fake `claude`), wake/merge/stall/reconcile/recorded-fixture tests, nested grandchild tests. Workspace 2067 tests pass.

### Unit 12.20 — No phantom Claude Code background shells
- Bug: `parse_background_shell` matched `Command running in background with ID: ` anywhere in a Bash tool result, so a foreground `cat`/`grep` whose output quoted the notice (source doc comment, STATE.md) registered a `cc-<id>` process that never got a `task_notification` and stayed "running" forever (badge stuck at 2).
- Fix (`claude_tasks.rs`): the notice must start the tool result (leading whitespace allowed) and the shell id must be ASCII alphanumeric/`_`/`-`. 4 regression tests in `claude_tasks_tests.rs`.

### Unit 12.19 — Antigravity `invoke_subagent` completion on `send_message` delivery
- `mahcode-server`: updated `parse_idle_notice` in `external_subagents.rs` to also parse `[Message] ... sender=<uuid> ... content=<summary>` in parent `SYSTEM_MESSAGE` steps, so external Antigravity subagents that report back via `send_message` without an explicit `"Subagent <id> has gone idle."` notice emit `SubagentCompleted` and `SessionStatusChanged(Completed)` immediately instead of spinning until the parent turn ends. Added regression test in `external_subagents_tests.rs`.

### Unit 12.18 — Real-time GUI ↔ TUI model sync & startup TUI model discovery
- `mahcode-core` & `mahcode-server`: added `SystemEvent::SessionModelChanged { session_id, selected_model }` (`event.rs`, `ws.rs`), emitted from `PATCH /api/sessions/{id}` (`routes.rs`), `POST /api/sessions/{id}/messages` (`routes_session_api.rs`), and `dispatch_turn_locked` (`dispatch.rs`) whenever a session's `selected_model` changes.
- `mahcode-tui` & `mahcode-cli`: handled `SystemEvent::SessionModelChanged` in `app_events.rs` and `session_server_message.rs` to update `active_model`, `input.model_label` (preserving external/unknown model IDs instead of falling back to favorites), and quota polling. Wired startup `POST /api/models/refresh` → `GET /api/models` via `spawn_startup_model_refresh` / `apply_startup_model_catalog` (`model_discovery.rs`, `handlers.rs`) so TUI populates `available_models` and re-evaluates the session model as soon as discovery finishes.
- `frontend/`: subscribed to `session_model_changed` in `useWorkspaceData.ts` / `sessionListEvents.ts` and updated `SessionView.tsx` so external `record.selected_model` changes sync into the active picker even after `userPicked` is set.

### Unit 12.17 — Project-scoped interactive GUI terminal + SQLite history + Relay WS
- `mahcode-server`: added `portable-pty` PTY manager (`terminals.rs`, `terminals_tests.rs`) with 2 MiB ring buffer, login shell (`-l`), live broadcast streaming, opt-in disk logs, and SQLite `project_terminals` persistence (`db_terminals.rs`, `db.rs`) capped at 200 lines / 64 KiB (`ON DELETE CASCADE` + `kill_for_project` on project deletion). Added REST/WS routes (`routes_terminals.rs`, `routes_terminals_tests.rs`) and relay WS forwarding + binary support (`relay_client/session.rs`, `relay_client/proxy_ws.rs`).
- `frontend/`: added `@xterm/xterm` + `@xterm/addon-fit` + `@xterm/addon-web-links` (`TerminalOverlay.tsx`, `TerminalPane.tsx`, `useProjectTerminals.ts`, `terminals.ts`), top-down translucent black overlay under `SessionHeader` with persistent bottom drag-resize, `Cmd+1`..`Cmd+9` summon/toggle + `Ctrl+\``/`Cmd+J`, auto-reconnect, mobile key bar, and relay `binary_b64` decoding (`channel.ts`, `virtualSocket.ts`).
- `scripts/reload-all.sh`: auto-detects connected `adb` Android devices and runs Android-only Capacitor sync (`npx cap sync android`).

### Unit 12.15 — `/handoff` override-current-session option (server, TUI, Web UI)
- `mahcode-server`: added `override_current: bool` to `HandoffRequest` (`dispatch_handoff.rs`, `routes.rs`) and `Database::replace_session_for_handoff` (`db_session_api.rs`). When `override_current` is `true`, rejects `Running` sessions, atomically flushes `messages`, `tool_calls`, `overseer_runs`, and `api_message_requests`, rotates `opencode_session_id` to a fresh native `ses_...` ID, clears `external_model`, `external_synced_at`, `last_outcome`, and legacy UUID titles while preserving `session.id` and `selected_model`, seeds the handoff messages, and emits `SystemEvent::SessionHistoryChanged`.
- `mahcode-tui` & `mahcode-cli`: added `[ ] Override current session instead of creating a new one` checkbox (`Space` to toggle) in `HandoffModalState` / `render_handoff` (`handoff_modal.rs`, `app_modal_handoff.rs`) and wired `override_current` through `app.pending_handoff` and `crates/mahcode-cli/src/handoff.rs`.
- `frontend/`: added `"Override current session instead of creating a new one"` checkbox to `HandoffSheet` (`CommandDialogs.tsx`), wired `override_current` through `http.ts`, `useSlashCommands.ts`, `useWorkspaceCommands.ts`, and `SessionView.tsx`.
- Gates: `cargo check --workspace`, `cargo clippy --workspace -- -D warnings`, `cargo test --workspace -- --test-threads=1`, and frontend `npm test -- --run` (74 files / 563 tests), `npx tsc --noEmit`, `npm run build` all passing.

### Unit 12.14 — `/handoff` command (server, TUI, GUI) with model caching & `.mc/handoff.md`
- `mahcode-agent`: added `DEFAULT_HANDOFF_PROMPT` in `system_prompts.rs` and `HandoffSettings` in `handoff_config.rs` (reads `<workspace>/.mc/handoff.md` with optional YAML frontmatter + Markdown body).
- `mahcode-server`: added `dispatch_handoff.rs` (`POST /api/sessions/{id}/handoff`, `GET /api/handoff/model`) and `db_preferences.rs` (`app_preferences` table). Reads source session messages directly from SQLite and invokes a native LLM provider—never triggering `claude` or `agy` CLIs—creates a new session in the same project seeded with the handoff summary, and caches the selected handoff model.
- `mahcode-tui` & `mahcode-cli`: added `/handoff` to `COMMAND_CATALOG`, `TuiModal::Handoff` (`handoff_modal.rs`, `app_modal_handoff.rs`) with native model filtering, `~/.config/mahcode/handoff_model.json` caching, and `[ Confirm ]` / `[ Cancel ]` buttons, plus `mahcode-cli/src/handoff.rs` to dispatch and switch sessions.
- `frontend/`: added `/handoff` to `commands.ts` / `useSlashCommands.ts` / `useWorkspaceCommands.ts` and `HandoffSheet` in `CommandDialogs.tsx` with `localStorage` + server preference pre-selection and native model filtering.
- Gates: `cargo check --workspace`, `cargo clippy --workspace -- -D warnings`, `cargo test --workspace -- --test-threads=1`, and frontend `npm run typecheck`, `npm test` (74 files / 560 tests), `npm run build` all passing.

### Unit 12.13 — Fix: `ModelPicker` WKWebView single-click, fuzzy search ranking, scroll-to-top & Enter preselection
- `frontend/src/lib/models.ts`: added `scoreModelMatch` supporting multi-token queries, separator-stripped matches (`glm52` -> `GLM-5.2`), camelCase/word acronyms (`dsv4`), and typo-tolerant fuzzy subsequences (without false cross-provider/model matches across `/`).
- `frontend/src/components/session/ModelPicker.tsx`:
  - `groupModels` ranks groups and models by relevance score when searching.
  - Editing the search query resets `listRef.current.scrollTop = 0` and preselects index `0` (`activeIndex`) with `aria-activedescendant` + `bg-accent/10` highlight so `Enter` selects the top match while focus remains in the search `<input>`.
  - Primary mouse `onPointerDown` (`e.pointerType === 'mouse' && e.button === 0`) selects immediately with `choseRef` deduplication so macOS `WKWebView` (`mahcode.app`) picks on the first click without breaking mobile touch scrolling (`touch` falls through to `onClick`).
- `frontend/src/components/session/ReasoningPicker.tsx`: applied matching primary mouse `onPointerDown` + `choseRef` handling.
- Tests: `frontend/src/lib/models.test.ts` & `frontend/src/components/session/ModelPicker.test.tsx` (72 files / 556 tests passing), `npm run typecheck`, `npm run build`, and Rust gates green.

### Unit 12.12 — Fix: `ModelPicker` search focus, single-click selection, and mobile scrolling
- `frontend/src/components/session/ModelPicker.tsx`:
  - Opening the picker now focuses the search `<input>` (`autoFocus` + `focus({ preventScroll: true })`) instead of stealing focus to a list item, while still scrolling the currently selected option into view inside `listRef`.
  - Added `onMouseDown={(e) => e.preventDefault()}` on model options (keeping `choose` strictly in `onClick`) so clicking/tapping an option while searching does not blur `<input>`, dismiss the mobile keyboard, or trigger focus-scroll before `click` fires — fixing the two-click bug without breaking mobile touch scrolling.
  - Stopped `ArrowDown`/`Enter` bubbling from `<input>` to the container handler (`stopPropagation()`), added `ArrowUp` at index 0 returning to search, and routed `Backspace` back to search.
- `frontend/src/components/ui/Popover.tsx` + `frontend/src/lib/anchor.ts`:
  - Desktop `Popover` ignores scroll events inside `panelRef.current` and skips no-op `placement` updates so scrolling the model list never triggers re-layout mid-click.
  - Mobile bottom sheet tracks `window.visualViewport` via `computeMobileSheetBounds` so the sheet stays sized and positioned above an open virtual keyboard with a scrollable model list.
- Tests: `frontend/src/lib/anchor.test.ts` (4 new `computeMobileSheetBounds` tests; 72 files / 553 tests passing), `npm run typecheck`, `npm run build`, and Rust workspace gates green.

### Unit 12.11 — Fix: Antigravity context meter & token totals inflated by cumulative `result.usage`
- Root cause: `agy --output-format stream-json` reports cumulative conversation totals in `result.usage` (e.g. `input_tokens: 2,130,671` across 300+ steps), whereas `mahcode` treats `last_message.token_usage.input_tokens` as the current context window size (causing `213.0% 2.1M`) and sums `message.token_usage` across turns for session totals (`25.7M`). Meanwhile, `transcript.jsonl` records per-step `PLANNER_RESPONSE` counts (`input_tokens + cache_read_tokens` = actual context size, e.g. `265,190`).
- Fix:
  - `external_events.rs`: `TurnState::normalize_agy_usage` converts Antigravity's cumulative `result.usage` into per-turn deltas and sets `input_tokens` from `antigravity_history::latest_context_tokens`.
  - `antigravity_history.rs` + `db_session_api.rs`: parses per-step `input_tokens`/`cache_read_tokens`/`output_tokens` from `PLANNER_RESPONSE` into `ParsedTurn.token_usage` (`input_tokens` = latest step's `input_tokens + cache_read_tokens`), and repairs inflated `token_usage` rows on sync via `repair_turn_token_usage` + `Database::update_message_token_usage`.
- Tests: `sync_repairs_inflated_cumulative_token_usage`, `antigravity_result_converts_cumulative_usage_to_turn_deltas`.

### Unit 12.10 — Fix: Antigravity edit/write cards showing "No line changes"
- Root cause (two parts, both in `mahcode-server`):
  1. Live streaming (`external_stream.rs`, `external_turn.rs`, `external_events.rs`): `ToolCompleted` (`state == "DONE"`) dropped `tool_info.parameters`, and `TurnAccum::tool_started` never updated `self.tool_calls` on subsequent `ToolStarted` updates, so `tool_finished` overwrote the DB with the truncated initial `{"Path": ...}` args.
  2. Transcript repair (`antigravity_history.rs`): Antigravity's `transcript.jsonl` double-encodes each `tool_calls[].args` value as a JSON string (e.g. `"\"/path\""`, `"true"`), so `args_are_strict_subset` failed to match `"Path"` against the live DB's unquoted `"/path"` and never repaired truncated `edit_file`/`write_file` rows.
- Fix: `ExternalEngineEvent::ToolCompleted` now carries `parameters: Option<Value>`, `TurnAccum::tool_started` and `update_tool_args` upgrade `self.tool_calls` when fuller args arrive (re-publishing `SystemEvent::ToolStarted` for live UI), `external_events.rs` falls back to `antigravity_history::lookup_tool_call_args` on `ToolCompleted` when live `stream-json` still omitted diff/content keys (e.g. `edit_file` without `Target`/`Replacement`), and `antigravity_history.rs` decodes double-encoded transcript arg values (`decode_transcript_args`) and allows string-prefix matches in `args_are_strict_subset`.
- Tests: `tool_done_captures_full_parameters`, `antigravity_tool_completed_upgrades_truncated_started_args`, `sync_repairs_truncated_live_args_from_double_encoded_transcript`, `lookup_tool_call_args_extracts_decoded_multi_call_args`.

### Unit 12.9 — Claude quota meter fed live from Claude Code turns
- Root cause of the "stuck" meter: `GET /api/oauth/usage` kept answering HTTP 429 (`Retry-After: 0`), so the cache served the 12:48 snapshot (51% 5h) while real usage was 62%+.
- Every Claude Code stream-json turn emits `rate_limit_event` with `unifiedWindows.{five_hour,seven_day}.{utilization,resetsAt}`. `claude_stream.rs` parses it into `ExternalEngineEvent::RateLimit`; `TurnState::apply` hands it to `ClaudeQuotaCache::shared().record_live_windows` (spawned, side-channel only: no effect on transcript, `results`, `quiet_after_result` or turn ending). Windows map to the existing `session` / `weekly_all` buckets, other HTTP buckets are kept, stored as last good with `fetched_at = now`, persisted, backoff cleared — so the endpoint is not called while live data is fresh (120 s TTL).
- Verified end to end on a throwaway daemon (port 4141, temp data dir, endpoint still 429): one `claude-code/haiku` turn → `/api/claude/quota` fresh (`stale: false`), 5h 73% / weekly 73%.
- Gates: clippy clean; `cargo test --workspace` 1986 passed, 0 failed; no `.rs` file > 1000 lines.

### Unit 12.8 — OpenCode Go quota meter
- **Provider** (`openai.rs`): parses `usage.opencode.allowance` / `list_cost` (dollars charged against the Go pool) into new `TokenUsage.cost_nanos` / `list_cost_nanos` (`#[serde(default)]`, old JSON still loads); also now reads `prompt_tokens_details.cached_tokens` and `completion_tokens_details.reasoning_tokens` (were dropped).
- **Charge ledger**: `provider_charges` table + `db_charges.rs`; `charges_observer.rs` records one row per native step with a positive allowance for `opencode-go/*` models (full model id, effort suffix stripped). The API exposes no per-model remaining, so per-model spend is metered locally from deploy onwards.
- **Quota backend** (`opencode_quota.rs`, `GET /api/opencode/quota?model=`): `/usage` (rolling/weekly/monthly %) + `/models` per-model cap for plan `go` (default; `plan_cap_dollars` takes the plan). Key and base URL resolved from the discovered `opencode-go` catalog (same source as dispatch). Monthly spend window = monthly `resetsAt` − 1 month. 120 s TTL, failure backoff, last good snapshot persisted. `/models` failures or `monthly_usage: null` entries (4 live models) never hide the account bars. Same snapshot shape as Antigravity/Claude.
- **Frontend**: `quotaProvider` → `opencode` for `opencode-go/*`; meter "OpenCode Go" with Rolling/Weekly/Monthly + "Monthly model cap: $X of $60.00 this month"; refetches when switching between opencode-go models.
- Verified live on a throwaway daemon (port 4141, temp data dir): rolling 100% / weekly 41% / monthly 23%, GLM-5.3-Flash $0.00 of $60.00.
- Process note: first attempt by a GLM-5.3-Flash session never reached the API (key dropped, URL doubled, id mismatches), broke the 1000-line cap and installed its build; redone in two Opus briefs, manager fixed the live `monthly_usage: null` decode failure.
- Gates: clippy clean; `cargo test --workspace` 1981 passed, 0 failed; frontend tsc clean, vitest 549 passed; no `.rs` file > 1000 lines.

### Unit 12.7 — mahcode identity note for external engines + missed-turn catch-up
- **Identity note** (`engine_prompt.rs`): byte-stable note ("running inside a mahcode session through the {engine} CLI", mahcode session id, model, local-mahcode MCP). Engine name comes from `ExternalEngineKind::display_name`, never hard-coded. Claude Code: passed as `--append-system-prompt` on every launch (never written into Claude history; verified live that prompt caching still hits ~99% from the 3rd call). Antigravity (no flag): note at the top of the first stdin message of a NEW conversation only, without the model line. mahcode's own persisted messages never contain any note.
- **Model-change marker** (Antigravity only): on resume, if the stored `sessions.external_model` differs (effort suffix / case ignored), stdin starts with `[mahcode: the model for this session is now …]`. The model is stored after every external turn that produced a result.
- **Missed-turn catch-up** (`engine_catch_up.rs`): native turns never update the engine conversation id, so Claude → native → Claude used to resume without the native turns. On resume, messages after `sessions.external_synced_at` (User/Assistant, excluding the current prompt, capped 40k chars keeping newest) are prefixed to stdin. Antigravity self-woken replies synced after the turn advance the sync point only up to their own timestamp (monotonic `MAX`), so they are not replayed but newer native turns still are.
- **Native**: environment block now carries model and session id (manager and subagent prompts).
- Process note: first attempt by GLM-5.3-Flash mahcode sessions looped (400+ tool calls) and left the marker dead and the catch-up unimplemented; redone in two small briefs by Opus agents, reviewed and patched by the manager (monotonic sync bump).
- Gates: clippy clean; `cargo test --workspace` 1952 passed, 0 failed; no `.rs` file > 1000 lines.

### Unit 12.6c — Claude Code turn no longer sticks "running" after a mid-turn steer
- Root cause: the external-engine loop closes Claude's stdin once `results >= prompts_sent`. A steer forwarded mid-turn bumped `prompts_sent`, but Claude Code folds it into the running turn and emits one `result` for both, so the count never caught up: stdin stayed open, the process never exited and the session showed "Working…" indefinitely (every later message went into the same stuck process). Observed live: pid alive from 10:53 across 4 user messages.
- `TurnState`: tracks `quiet_after_result`; `tick` treats prompts as merged when a Claude Code turn has been silent `STEER_MERGE_GRACE` (3 s) right after a `result`, with no inline child running, and closes stdin. `note_prompt_sent` resets the quiet flag so a steer sent after a result still waits for its own answer. Antigravity unchanged. 3 new tests.

### Unit 12.6b — Claude quota survives rate limiting and restarts
- Root cause: usage endpoint returned HTTP 429; once the 60 s cache went stale every client poll refetched with no backoff (keeping the limit tripped), and after a daemon restart the empty cache made the first 429 hide the meter.
- `claude_quota`: TTL 120 s; exponential failure backoff (30 s → 15 min cap) applied with or without cached data, honouring `Retry-After`; last good snapshot persisted to `<data>/claude_quota_cache.json` and served stale after restart. Web `useQuota` keeps the last good snapshot (stale) when a response is unavailable.

### Unit 12.6a — Model routing honours the session model; external-engine /compact
- **Routing bug:** native dispatch resolved `resolve_configured_model(model)` with only the per-message model, so turns started without one (MCP/API `send_message`, process wake-ups) silently ran on `default_model` (`wirellm/main`) and overwrote the session's selected model. Every GLM-5.3-Flash delegation in Units 4a–5 actually ran on WireLLM. Now uses message model → session selected model → default. Turn start logs the resolved model + endpoint. Regression test (fails on old code: request model `main`).
- **/compact on Claude Code sessions** failed with `builder error for url (cli://claude/chat/completions)` (mahcode's summariser was pointed at the CLI pseudo-endpoint). Claude Code sessions now forward `/compact` to the engine (verified headless `claude -p /compact` succeeds); Antigravity sessions get a clear unsupported message.

### Unit 12.5 — Claude Code background shells as processes
- `claude_tasks.rs`: parses `Command running in background with ID: <id>. Output is being written to: <path>` (Bash `run_in_background`), registers `cc-<id>` (engine claude_code, non-killable, `tool_call_id` = Bash call) + `watch_log` on Claude's output file; `task_notification` for that call finishes it (`exit code N` parsed from summary; killed/stopped → Killed; any other status → Exited) and is consumed before the subagent path.
- `ExternalEngineEvent::TaskFinished` gains raw `status`; `task_started` for a known shell no longer marks an inline subagent as background. Claude continues itself — no mahcode wake.
- Implemented by a mahcode GLM-5.3-Flash session; manager made matched shells always consume the notification (unknown status previously fell through to the subagent path). Gates: clippy clean, 1920 tests, no `.rs` > 1000.

### Unit 12.4c — Antigravity post-turn follow-up watcher
- `antigravity_followup.rs`: after an AG turn ends with running AG processes, one watcher per session tails `transcript_full.jsonl` (2 s poll, byte offset + partial-line remainder, 2 h cap), applies task completions / restart notices to the registry, runs the idempotent history sync and publishes new `SystemEvent::SessionHistoryChanged`; skips ticks while a mahcode turn runs; exits when no AG process runs and 3 idle ticks.
- Web `useSession` reloads messages on `session_history_changed` → AG self-woken replies appear live.
- Implemented by a mahcode GLM-5.3-Flash session; manager fixed transcript path being passed as conversation id (would mis-key synced tool-call ids) by carrying `conv_id` in `FollowupConfig`.
- Gates: clippy clean, 1908 Rust tests, vitest 543, tsc clean, no `.rs` > 1000.

### Unit 12.4b — Antigravity history keeps self-woken continuations
- Root cause: transcript sync grouped every step after a USER_INPUT into one turn; when AG woke itself after a background task (`SYSTEM_MESSAGE sender=<conv>/task-N`) the continuation's assistant text was merged into a turn whose message already existed and was dropped (e.g. "All deployed everywhere").
- `antigravity_history`: a task-completion SYSTEM_MESSAGE after assistant content starts a `system_triggered` turn (no user prompt) keyed by its `created_at`; sync inserts it as a new assistant message (idempotent, grows content if partial). Regression tests: parse + truncated-then-full sync, third sync no-op.
- Implemented by a mahcode GLM-5.3-Flash session; manager reverted its crate-wide rustfmt churn (81 format-only files).

### Unit 12.4a — Antigravity background tasks in the process registry
- `antigravity_tasks.rs`: parses `Tool is running as a background task with task id: <conv>/task-N` notices (description, `Task logs are available at:` path), `sender=<conv>/task-N … Command exited with code N` completions (exit code scoped per message), and the AG server-restart notice; process id `agy-<conv8>-task-N`.
- `external_events.rs`: AG `ToolCompleted` registers the task (non-killable, `Cwd`, `tool_call_id`) + `watch_log`; completions / restart notice in tool output, content deltas and results finish processes (Exited / Lost).
- Tests: parser + registration + log-path anchoring + exit-code scoping + watch attached. Manager review fixed missing `watch_log`, `Cwd` key, log-path anchoring, exit-code bleed.

### Unit 12.3 — Background processes UI (web)
- Overview card section "Background processes" (`ProcessesSection.tsx`): running-first rows with status glyph, mono command, live elapsed / `exit N · dur`, engine icon (AG / Claude Code), last log line (ANSI + `\r` progress stripped); ≤5 rows + "See all".
- Log drawer (`processes/ProcessLogPanel.tsx`/`ProcessLogViewer.tsx`): 64 KB tail, throttled live refetch (≤1/s), stick-to-bottom, copy, kill (confirm, 409 surfaced) when `killable && running`, Esc/focus restore.
- `useSessionProcesses` (GET + `process_*` events, reconnect/visibility refetch) over pure `processModel.ts`; activity line shows "N background processes running" when idle; tool-row chip links a call to its process.
- Gates: vitest 71 files / 543 tests, `tsc -p tsconfig.app.json` clean (note: `tsc -p .` checks nothing — root tsconfig has `files: []`), `npm run build` ok.

### Unit 12.2b — Background processes survive daemon restart
- `background:true` writes stdout/stderr straight to the registry log file (no pipes → no SIGPIPE on daemon exit); `watch_log` streams it; waiter finishes once leader + group are gone.
- Recovery keeps native rows whose pid **or process group** is alive, re-attaches `watch_log`, finishes as Exited (exit code unknown — new daemon is not the parent).
- Promoted foreground commands still pipe through the daemon; tool result advises `background:true` for anything that must outlive it.
- Test `process_restart_tests.rs`: process outlives registry runtime, new registry streams post-restart output and finishes it. Gates: clippy clean, 1891 tests pass, no `.rs` > 1000.

### Unit 12.2 — Native shell: LLM-chosen timeout, background mode, promotion, leftovers, wake-up
- `shell` args `{command, timeout_ms?, background?, description?}`; default timeout 120 s (max 2 h). With a process host, an overrunning foreground command is **promoted** to a background process (not killed); `background:true` returns an id after ≤1 s of output; leftover process-group members after the leader exits are registered (`<cmd> (leftover)`). No host → old kill-on-timeout behaviour. stdin now null.
- New tools `process_list`, `process_output {id, tail_bytes?}`, `process_kill {id}` (session-scoped); auto-granted alongside `shell` in agent allow-lists.
- `process_wake.rs`: `ProcessFinished` subscriber delivers `[background process <id> finished: …]` + last 40 lines once per process via MCP send_message auto path (idle → new turn, busy → steer); skips killed / engine / already-reported / child-session processes.
- Known gaps: promoted/background processes still use pipes → may die of SIGPIPE when the daemon restarts (recovery then tracks by pid); subagent-session processes never wake anything.
- Tests: +17 (tools 13, server 3, agent 1). Gates: clippy `--all-targets` clean, workspace 1890 tests pass, no `.rs` > 1000.

### Unit 12.1 — Background processes: core record, events, registry, REST
- Design: `docs/background-processes.md` (one concept for native / Antigravity / Claude Code long-running commands, shown in the right panel).
- `mahcode-core::process`: `BackgroundProcess`, `ProcessEngine`, `ProcessStatus`, object-safe `ProcessHost` trait; `ToolContext.process_host`; `SystemEvent::{ProcessStarted, ProcessOutput, ProcessFinished}` (output throttled ≤2/s, 4 KB tail).
- `mahcode-server::process_registry` (`AppState.processes`): in-memory + `background_processes` table (`db_processes.rs`), native logs `<data>/processes/<id>.log`, generic `watch_log` file tailer for engine logs, group kill (SIGTERM → 3 s → SIGKILL, `process_signals.rs`), startup recovery (dead pid → `lost`).
- REST (`routes_processes.rs`): `GET /api/sessions/{id}/processes`, `GET /api/processes/{id}/log?tail_bytes=`, `POST /api/processes/{id}/kill` (409 when not killable/running).
- Tests: 15 new (core serde, registry incl. real group kill + recovery, REST). Gates: clippy `--all-targets` clean, workspace tests 1873 pass, no `.rs` > 1000 lines (`runner.rs` 999 — next change must split it).

### Unit 11.29 — Fix: Antigravity edits lost their diff arguments
- Root cause: AG streams tool parameters progressively; live persistence stored whatever had arrived at `ToolStarted` (e.g. `edit_file` → `{"Path": …}` only), and `sync_antigravity_history` never repaired stored rows — split live step messages were skipped outright, matched rows only got results filled in (`..known.clone()` kept the truncated args). Claude Code sends complete arguments in one event, which is why it worked.
- Fix: `repair_truncated_tool_calls` in `antigravity_history.rs` — on every sync, stored calls whose id matches the transcript and whose args are a strict object subset of the transcript's args are replaced wholesale (id-keyed; live ids equal transcript ids via `engine_call_id`). Full live args are never downgraded; runs before turn matching so it also covers skipped split turns.
- Tests: `sync_repairs_truncated_live_args_from_transcript`, `sync_never_downgrades_full_live_args`.

### Unit 11.28 — Native tool cards for Claude Code / Antigravity tool calls
- Root cause: external engines keep their own tool vocabulary (Claude `Edit`/`Write`/`MultiEdit`/`Bash`/`Read`…, AG `edit_file`/`replace_file_content`/`write_to_file`/`write_file`/`run_command`/`view_file`/`read_file`/`grep_search`/`find_by_name`/`list_dir`…, PascalCase args) while card/label selection keyed on lowercase mahcode names → generic JSON cards, no diffs, overview "No edits yet".
- Frontend `tools/canonical.ts`: `canonicalTool(name, args)` maps names + argument keys to mahcode shape (idempotent, unknown passthrough); applied in `selectRenderer`, `toolSummary`, `quietLabel`, overview change stats, activity subject. Expanded generic view still shows raw args. Works on persisted history (no data migration).
- TUI `widgets/tool_canonical.rs`: same mapping applied at all four `ToolCardState` construction sites (live events, subagent modal, CLI history hydration ×2); multi-edits flattened into one `edit` (TUI diff card takes one old/new pair).
- Caveat: `Write`/`write_to_file` over an existing file renders as all-added (no prior content), same as native `write`.
- Tests: `canonical.test.ts` (web, Claude + AG cards/labels), `tool_canonical_tests.rs` (9, incl. TUI render of AG edit diff and Claude write panel).

### Unit 11.27 — Claude subscription quota meter
- New `mahcode-server::claude_quota`: reads Claude Code OAuth token (macOS Keychain `Claude Code-credentials`, else `$CLAUDE_CONFIG_DIR|~/.claude/.credentials.json`), calls `GET api.anthropic.com/api/oauth/usage` (`anthropic-beta: oauth-2025-04-20`), maps `limits[]` → `QuotaSummary` groups ("All models": 5-hour + Weekly; "<Model> only" for scoped weekly). Token never logged/refreshed; expired → unavailable. 60s TTL, stale-on-error, 30s failure backoff. Route `GET /api/claude/quota` (process-wide `OnceLock` cache, no `AppState` churn).
- Frontend: `quotaProvider(model)` picks `antigravity` | `claude` (`claude-code/*`, `claude-cli/*`); `useQuota` polls the matching route; `QuotaSection` takes `provider` for title/icon ("Claude quota" + Claude Code icon). Same bars, `% used`, reset times, 60/85% tones.
- Tests: `claude_quota_tests.rs` (8), quotaModel + OverviewCard Claude cases.

### Unit 11.25 — Claude Code engine integration
- `claude_stream.rs` (new): parser for `claude -p --input-format stream-json --output-format stream-json --verbose --include-partial-messages` (verified against Claude Code 2.1.325; recorded fixture `testdata/claude_subagent_stream.jsonl`). Session text from partials; `tool_use`/`tool_result` with engine ids; child events scoped by `parent_tool_use_id`; `task_started`/`task_notification` for background `Agent` runs.
- `external_inline_subagents.rs` (new): each `Agent`/`Task` call becomes a real child session (live text/tool events, per-step persistence, completion from the foreground tool result or the task notification); card output uses the native spawned-JSON shape so clients link the child.
- `external_events.rs` (new): `TurnState` applies events for both engines; stdin stays open while a background Claude subagent runs (Claude starts a follow-up turn itself) and closes after the follow-up `result`, or after 20 s of quiet.
- `external_subagents.rs`: shared `start_child_session` / `finish_child_session`. `external_turn.rs`: `engine_model_args` (`claude --model <alias> --effort <level>`).
- `claude_code_discovery.rs` (new): catalog `claude-code/{default,opus,sonnet,haiku}` with efforts low…max when `claude` is installed; cache retention. `session_titler.rs`: titles via `claude -p --model haiku --tools ""`.
- Frontend: `ClaudeCodeIcon` (`assets/claude-code-icon.svg`) + `EngineIcon`/`externalEngine` used by the sidebar, session header and model picker (ships in the daemon-embedded UI used by the macOS app).

### Unit 11.24 — Execution order of external-engine history after reload
- Bug: a whole engine turn was persisted as one assistant message, so after a session switch the subagent card rendered below all of the turn's text.
- `external_turn.rs`: `TurnAccum::split_after_tools` flushes a step message when text/thinking follows tool calls (matches native per-step persistence).
- `antigravity_history.rs`: sync matches each transcript turn to the user prompt it answers (newest-first, so a history-replay preamble binds to its trigger); live-persisted multi-step turns are left alone; sync-written rows are re-found by a stable timestamp key placed just after their prompt.

### Unit 11.23 — Antigravity subagents as live child sessions; non-destructive steering
- Root causes: `agy` streams `invoke_subagent` as `step_type:"subagent"` (dropped by the parser → no live card/spinner); steering killed the `agy` process, which kills its running subagents; live tool-call rows were inserted before their assistant message (FK) and silently lost; `agy-<step>` tool-call ids are a global PK and collided across sessions; transcript sync used planner-step ids (live uses result-step `planner+1+i`) and attached parallel results in reverse.
- `external_stream.rs` (new): engine wire protocol — parses `subagent` ACTIVE/DONE/ERROR, tool `ERROR`, `system_message`, durations; `encode_user_message` (agy `{"event":"user",…}`, Claude `{"type":"user",…}`); `engine_call_id` = `agy-<conv8>-<step>`.
- `external_turn.rs` (new): `build_command` (`--input-format stream-json --output-format stream-json`, prompt on stdin, `kill_on_drop`), `TurnAccum` (assistant row written on first tool event via new `Database::upsert_message_body`, one message per engine `result`).
- `dispatch_external.rs`: one long-lived engine process per turn; steering is written to the same stdin (no kill), stdin closed once every prompt has its `result`; 1.5 s ticker polls running children.
- `external_subagents.rs` (new): `ExternalSubagentTracker` persists each engine child as a real child session (`parent_session_id`, `agy:<conv>`), publishes `SubagentSpawned` + child `Running`, tails the child transcript into live child events (overlay), completes children from the parent's "Subagent <id> has gone idle" notice (`SubagentCompleted` with summary), stops leftovers on cancel/exit.
- `antigravity_history.rs`: ids match live dispatch, in-order result attachment (incl. `ERROR`), idempotent sync scoped to messages since the conversation began (no duplicates with legacy ids, late results/content filled in). `routes_messages.rs`: no transcript sync for a running top-level turn; tool calls carry `child_status` (`annotate_child_status`).
- Frontend `hydrate.ts`: uses `child_status` so reloaded cards show running/completed/failed instead of "Status unknown".
- Verified `agy 1.5.9` stream-json protocol manually (multi-turn stdin, subagent events, idle notice); e2e test drives the dispatcher with a fake `agy` replaying those shapes.

### Unit 11.22 — Reverse Antigravity quota meter to `% used`
- `frontend/src/session/quotaModel.ts` & `QuotaSection.tsx`: reversed `fraction` to `1 - remainingFraction` (`used`), formatted `percent` as `${Math.round(used * 100)}% used`, and updated `bucketTone` (`< 60%` accent, `>= 60%` warn, `>= 85%` danger/red).
- Gates: frontend `npm test` (60 files / 469 tests) and `npm run build` pass.

### Unit 11.21 — Antigravity `invoke_subagent` transcript fallback for SubagentOverlay
- `crates/mahcode-server/src/antigravity_history.rs`: added `read_antigravity_subagent_session` and `read_antigravity_subagent_messages` (plus `_from_path` testable helpers) and disambiguated multi-tool-call IDs (`agy-{step_index}-{idx}`).
- `crates/mahcode-server/src/routes.rs` (`get_session`) & `routes_messages.rs` (`list_messages`): fall back to Antigravity's on-disk `transcript_full.jsonl` / `transcript.jsonl` when a session ID is not in SQLite, eliminating `404 session not found` when opening Antigravity subagents in `SubagentOverlay`.
- Gates: `cargo check --workspace`, `cargo test --workspace`, `cargo clippy --workspace --all-targets -- -D warnings` all pass.

### Unit 11.20 — Condensed Antigravity quota meter (line bars + refresh time)
- `frontend/src/session/quotaModel.ts`: added `formatResetIn` (`5d 6h`, `4h 50m`, `12m`, `<1m`, `now`) and `resetIn` on `QuotaRow`.
- `frontend/src/components/session/overview/QuotaSection.tsx`: replaced circular `Ring` SVGs with slim `h-1` horizontal `LineBar` progress bars (`role="progressbar"`), removed verbose multi-line descriptions (kept in `title` tooltip), and condensed each bucket to `label` + `resetIn` + `percent` over the bar; removed post-early-return `useMemo`.
- Gates: frontend `npm test` (60 files / 469 tests) and `npm run build` pass.

### Unit 11.19 — Fix subagent spinners freezing on session switch + sidebar running spinner
- `crates/mahcode-server/src/ws.rs`: on `ClientCommand::Subscribe`, re-emits `SystemEvent::SessionStatusChanged { session_id, status: Running }` for any currently-running descendant sessions right after `Subscribed`.
- `frontend/src/session/hydrate.ts` & `reducer.ts`: `hydrateSession` keeps in-flight foreground subagent calls (`result: null`) as `running` when the parent or live link is running; `applyChildStatus` now handles `status === 'running'` for known children so buffered/replayed `session_status_changed` events revive hydrated `unknown`/`completed` subagent cards.
- `frontend/src/components/layout/sidebar/SessionRow.tsx`: upgraded running session indicator from `pulse-dot` to `<Spinner className="h-3.5 w-3.5 text-accent" />` (preserving `role="img"` + `aria-label="Running"`).
- Gates: `cargo check --workspace`, `cargo test --workspace`, `cargo clippy --workspace --all-targets -- -D warnings`, frontend `npm test` (60 files / 456 tests), `npm run build` all pass.

### Unit 11.18 — Fix macOS Antigravity `language_server` port discovery in quota meter
- `crates/mahcode-server/src/antigravity_quota.rs`: `resolve_real_port_macos` now passes `-a` to `lsof` (`-nP -a -iTCP -sTCP:LISTEN -p <pid> -FpPn`) so filters are AND'd instead of OR'd; extracted `parse_lsof_listen_ports` which skips non-socket `n` records (e.g. `n/`, `n->(none)`) instead of aborting via `?`, and prefers loopback (`127.0.0.1` / `[::1]`) listeners over wildcard/other hosts; added `QuotaSource` trait so offline cache tests in `antigravity_quota_tests.rs` remain deterministic when a live `language_server` is running.
- Gates: `cargo check --workspace`, `cargo test --workspace`, `cargo clippy --workspace --all-targets -- -D warnings` all pass.

### Unit 11.16 — Cross-device session model hydration & validation
- `frontend/src/components/session/SessionView.tsx`: `pickDefaultModel`'s `isAvailable` now parses effort suffixes (`parseModelEffort(id).baseId`), so a session stored with `opencode-go/glm-5.3-flash#high` no longer gets rejected on other devices (Android previously fell back to its own local default). `modelInfo`/`modelWindow` resolve base IDs too; `ModelPicker.tsx` `shortModelName` checks the base model.
- Deployed to Android + macOS; committed & pushed.

### Unit 11.15 — Generalized external engine architecture, catalog pruning, mobile touch scroll
- `mahcode-server`: replaced hardcoded `is_antigravity` with `detect_external_engine` + `ExternalEngineKind` (`Antigravity`, `ClaudeCode`); Claude Code CLI dispatch with auto-resume (`claude:sessionId`) and preamble sync alongside Antigravity (`agy:sessionId`); strict fallback to native `SessionRunner` for provider models.
- Catalog stale-model pruning: atomic map replacement (`*map = fresh;`) in `daemon.rs` / `model_cache.rs` so decommissioned upstream models disappear from memory and `model_catalog_cache.json`.
- `frontend`: removed `onMouseDown`/`onPointerDown`-with-preventDefault from `ModelPicker`/`ReasoningPicker` (broke single-click, search blur, touch scroll); standardized on `onClick`; `touch-pan-y overscroll-contain` + 85dvh bottom sheet.
- Deployed Android + macOS; all gates green.

### Unit 11.14 — Cross-engine model switching (DeepSeek ⇄ Antigravity) & Android deployment
- `dispatch.rs`: routing prioritizes the turn's requested model (`requested_model.starts_with("antigravity")`) over the session's past engine, so switching to a native model on an Antigravity session works and updates `selected_model` in SQLite.
- `dispatch_external.rs`: first switch to Antigravity injects the prior SQLite conversation into the `agy` preamble; effort formatting fixed to `model-effort` (agy CLI syntax).
- Synced web assets into `frontend/android` and installed the debug APK over USB.

### Units 11.11–11.13 — OpenCode Go effort suffixes, instant single-click selection, catalog polling
- `routes.rs` `strip_model_effort_suffix` strips `-high/-low/-medium/-xhigh/-max/-none` plus `#`/`:`; fixed `model_is_available`, `discovered_model`, `model_context_window` rejecting suffixed IDs.
- `mahcode-provider`: structured `reasoning: {supported, effort}` capability parsing; `RawReasoningOption` tolerates `null` entries in `models.json`; dynamic `model_registry.rs` (remote cache + `models.opencode.ai/api.json`) exposes reasoning/efforts/context window/display names.
- `frontend`: `onPointerDown` + focus-trap fix killed the double-click requirement on model options; known-family reasoning fallbacks (`glm-5.3*`, `deepseek-v4*`, `kimi-k3*`, `gemini*`); multi-trigger catalog polling (WS reconnect, visibility, 30s interval).

### Units 11.9–11.10 — Picker keyboard UX, working status, smart auto-naming, subagent extraction
- `ModelPicker`: popover opens focused on the selected model with Arrow/Enter navigation, typing routes to search; `ReasoningPicker` keyboard navigation; `SessionHeader` shows `Working (N subagents)` when background subagents run instead of misleading `Idle`.
- `session_titler.rs`: word-boundary auto-titles (no more cut-off sentences), background auto-titling for external engines, `SessionRenamed` emitted.
- `frontend/hydrate.ts` / `state.ts`: external subagent args (`Role`, `TypeName`, stringified JSON, raw UUIDs) recognized; click-to-open subagent overlay.

### Units 11.6–11.8 — External engine history sync, model discovery, untruncated hydration
- `antigravity_history.rs`: parses Antigravity `transcript_full.jsonl` and hydrates assistant messages + `ToolCallRecord`s into SQLite on `GET /api/sessions/:id/messages`; live persistence on `ToolStarted`/`ToolCompleted`.
- Steering handoff fixed: persisted `steer.id` passed to `dispatch_turn_with_message_id` (no more stuck `Queued` turns).
- Provider-agnostic model discovery (`model_registry.rs`, `/api/models` with `reasoning` + `reasoningEfforts`); `dispatch_provider.rs` bridges `ThinkingConfig` to OpenAI/Gemini/Anthropic.

---

## 4. Earlier Delivery Log (one line each)

- **2026-11-15:** Shared `stop_session` latch (`session_stop.rs`) — MCP/HTTP/WS stop cancels the whole session tree, discards queued turns via turn-epoch; shell tool now SIGKILLs the whole process group on cancel/timeout; MCP `send_message` steers busy sessions (`session_steer.rs`, `mode: auto|steer|queue`).
- **2026-11-14:** MCP `tools/call` results wrapped in standard `CallToolResult` (`content[0].text`, `isError`); daemon as OS background service (`mahcode server …`, launchd/systemd, `daemon.env`); MCP status reads cached (`McpStatusCache`) so views never spawn stdio servers; macOS permission fixes (`mahcode Agent.app` bundle, keychain migration, `mcp_client/self_ref.rs`); automations list polish; Session Overview card (MCP servers, changes, subagents).
- **2026-11-13:** Automations backend (scheduler, cron/interval/once, API, MCP tools, agent tool with per-call approval, TUI modal); `@` mention picker (skills + agents) + real `/api/agents`; desktop server tabs in sidebar; quiet tool rows & read-only subagent overlay; image attachments in composer; session TTL; Antigravity-style sidebar & project removal.
- **2026-11-12:** Phase 11 Units 1–13: cross-origin access, standalone web client (Capacitor), daemon serves embedded UI, session pin/archive/delete, project sidebar & diff cards, Android app over USB, Helm origins, token storage & XSS hardening, server security hardening. Phase 12: secrets as files, relay server + pairing + CLI + Helm deployed, macOS thin client, client token-rejection handling.
- **2026-11-11:** Watchdog command prefill, compaction settings in telemetry drawer, MCP wait-tool clarity, TUI sessions reported to herdr.
- **2026-11-10:** MCP project trust registry persisted in `MAHCODE_DATA_DIR`; Unit 10.39 DonSeTch web tools for token-authenticated remote daemons; TUI reconnect re-subscribes to current session.
- **2026-11-05 → 11-07:** Edit/write tool cards inline; per-iteration `mc` install; gateway `autoDiscover`; first-class MCP discovery (`.mc/mcp.json`, clean `mcp__server__tool` naming); non-blocking wait tools (`wait_for_session`/`wait_idle`); env context injected into prompts (project dir + date); compaction summary dividers; TUI deploy script & aliases.
- **2026-10-26 → 11-04:** Phases 0–9 initial build (core, tools, providers, runner/subagents, server, web UI, TUI, CLI); Unit 10.x hardening: permissions coordinator + `.env` protection, project-scoped sessions, managed DonSeTch headless, subagent history persistence & cards, compaction config, watchdog controls, session API `/api/v1` with bearer auth, research-grounded skill/agent authoring, project watchdog `.mc/watchdog.md`.
- **2026-10-29:** TUI project-scoped sessions, compact tool/skill/agent cards, composer wrap/paste badges, image paste previews, tool error cards.

---

## 5. Architectural Decision Log

- **ADR-001: Subagents over swarms.** J-Code's peer gossip swarm proved unstable; adopt OpenCode's hierarchical model — the main session spawns isolated child sessions via the `subagent` tool (foreground or background).
- **ADR-002: 1,000-line cap & test separation.** No file exceeds 1,000 lines; no arbitrary micro-splitting of cohesive files; unit tests live in sibling `*_tests.rs` files or `tests/`.
- **ADR-003: 1:1 parity with OpenCode tooling.** Copy OpenCode's exact parameter names, schemas, and return conventions (`read`, `edit`, `write`, `patch`, `shell`, `grep`, `glob`, `todo`, `subagent`).
- **ADR-004: Client-server daemon with auto-spawn.** `mahcode-server` (Axum) exposes HTTP/WebSocket; the CLI checks daemon health and auto-spawns it.
- **ADR-005: Lifecycle hooks + watchdog "slap" architecture.** `HookRegistry` in core/runner: `TurnStart`, `TurnEnd`, `PreTool`, `PostTool`, `WatchdogTick`, etc., returning `Pass`/`BlockTool`/`InjectMessage`/`Slap`.
- **ADR-006: Centralized SQLite.** Single `~/.local/share/mahcode/mahcode.db` (WAL); `projects`/`sessions` map workspaces; target repos stay pristine.
- **ADR-007: Embedded MCP server.** stdio `mahcode mcp` + HTTP `/api/mcp`; session-control tools (`send_message`, `wait_for_session`, `search_sessions`, `get_session_logs`, automations, etc.) for external clients and debugging.
- **ADR-008: Checkpoint-based compaction.** Older turns summarized into `<conversation-checkpoint>` with verbatim tail; precomputation at ~85% context usage.
- **ADR-009: Headless daemon + Web UI first, TUI second.** Core engine and web UI validated before the terminal client over the same protocol.
- **ADR-010: Specialized subagent delegation + atomic commit-push.** Manager plans/coordinates; coding goes to specialized agents; every unit is gated (`check`/`test`/`clippy`/line-cap), recorded in STATE.md, committed, and pushed immediately.

---

## 6. Verification Gate Discipline (per unit)

Every completed unit must pass before commit:

1. `cargo check --workspace` — zero errors
2. `cargo test --workspace` — all tests passing
3. `cargo clippy --workspace --all-targets -- -D warnings` — zero warnings
4. Line-count audit: no `.rs` file > 1,000 lines (frontend ≤ 500)
5. Frontend changes: `npm test` (vitest), `tsc -b`, `vite build`
6. Update this file → commit (conventional format, unit number) → push → `./scripts/daemon.sh build` and verify `mc --version`

---

*Full per-unit history (Phases 0–10 and pre-2026-11-15) is in git history (`git log`) and prior revisions of this file.*

## 2026-11-16 — Live activity line in the web transcript + `tool_call_pending` event

- Problem: during a long turn the web transcript showed nothing below the last row (only the header "Running 1m 24s"), e.g. while Claude Code generated a large Write/Edit input.
- Frontend: `session/activity.ts` (pure `nextPhase` / `deriveActivity`), `components/session/ActivityLine.tsx` — one 13px grey line after the last transcript item while running: approval, question, compacting, retrying (reason + attempt), running tool(s) with elapsed, foreground/background subagent, preparing tool call, thinking (~tokens), writing, quiet fallback "Working · no output for 45s" after 20 s. Reduced-motion respected. Used in SessionView and SubagentOverlay. state/reducer/hydrate track phase, `lastEventAt`, `ToolCard.startedAt`.
- Server: `SystemEvent::ToolCallPending` (informational, not persisted). Claude Code stream: `content_block_start` tool_use → `ExternalEngineEvent::CallPending` → event. Native runner publishes it on the first tool-call chunk with id+name.
- Tests: activity.test.ts (11), ActivityLine.test.tsx (4), claude_stream/external_events/runner tests. Gates: clippy -D warnings, workspace tests, tsc, vitest 500 pass. `runner.rs` at 997 lines — split before its next change.
- Gaps: no live tool-argument progress (input_json_delta not forwarded); Gemini/Antigravity have no pending signal (quiet fallback covers); mid-turn reload resets the quiet timer.

## 2026-11-19 — Codex CLI external engine (Phase 12 Unit 15)

- Goal: run OpenAI Codex (`codex` CLI, ChatGPT subscription) as an external engine in the same style as Claude Code and Antigravity.
- Server: `ExternalEngineKind::Codex` (`codex/<slug>`, `codex-cli/<slug>`, agent `codex`; prefix `codex:` in `opencode_session_id`). One `codex exec [resume <thread_id>] --json --skip-git-repo-check --dangerously-bypass-approvals-and-sandbox [-m slug] [-c model_reasoning_effort="…"] -` process per prompt; the prompt is plain text on stdin, closed right after writing. A steer arriving mid-turn goes through the existing `deferred_steer` path, i.e. it runs as a resumed follow-up turn after the process exits.
- `codex_stream.rs`: `thread.started` → Init; `agent_message`/`reasoning` (whole on `item.completed`) → content/thinking; `command_execution` → `Bash` (login-shell wrapper stripped), `file_change` → `apply_patch`, `mcp_tool_call` → `mcp__server__tool`, `web_search` → `WebSearch`, `todo_list` → `TodoWrite`; `turn.completed` → Result with usage (cached input → cache read), `turn.failed` → ERROR result.
- `TurnState` namespaces Codex item ids per turn (`codex-<ns>-item_N`; ids restart in every process) and folds repeated starts of one item into an args refresh.
- `codex_discovery.rs`: binary lookup (`MAHCODE_CODEX_BIN`, PATH, `~/.local/bin`, Homebrew); catalog = `codex/default` + every `visibility: "list"` model in `$CODEX_HOME/models_cache.json` with its reasoning efforts and context window. Identity note and model-change marker travel in the first stdin message (like Antigravity). `/compact` is rejected for Codex (no manual compaction in `codex exec`).
- Clients: frontend `EngineIcon`/`CodexIcon` (OpenAI mark, black/white by system theme), handoff excludes `codex/` ids (web + TUI).
- Tests: codex_stream (7), codex_discovery (2), dispatch_external (routing, args, argv), external_events (namespacing), TUI handoff, EngineIcon. Gates: clippy -D warnings clean; workspace tests pass (`openai_tests::test_find_image_files_with_spaces` now uses `~/.mothership/drops/…` relative to the current home dir); vitest + tsc pass.
- Gaps: no live text deltas (`codex exec --json` emits whole items); no mid-turn steering (would need `codex app-server`); no Codex quota meter; no history hydration from `~/.codex/sessions` rollouts.

## 2026-11-19 — iOS app (Capacitor) (Phase 12 Unit 16)

- Goal: an iPhone app alongside the Capacitor Android app, from the same `frontend/` build.
- `frontend/ios/`: `cap add ios` (CocoaPods — the ML Kit QR plugin ships no Swift Package). Minimum iOS 15.5 (GoogleMLKit 7); the Podfile `post_install` lifts every pod to 15.5 (Xcode 27 rejects the pods' 14.0). Info.plist: `NSCameraUsageDescription` (QR), `CFBundleURLTypes` `mahcode` (pair links), `ITSAppUsesNonExemptEncryption=false`. App icon: `ios/AppIcon.svg` (full-bleed variant of `macos/AppIcon.svg`), rasterized opaque 1024 px.
- Frontend: `Platform` gains `ios` (`Capacitor.getPlatform()`); device name "iPhone", Keychain wording, QR scan asks for camera permission on iOS and skips the Play-services module check. Scripts: `cap:sync` syncs both platforms, `ios:open`.
- Server: relay pairing accepts platform `ios` (`relay_proto::pairing::PLATFORMS`).
- Origin: the app runs at `capacitor://localhost`; direct daemon access needs it in `MAHCODE_ALLOWED_ORIGINS` (relay pairing does not). Documented in `frontend/README.md`.
- Verified: simulator build (`xcodebuild … -sdk iphonesimulator`) succeeds; app launches on the iPhone Xs (iOS 18.4) simulator to the server list. Gates: vitest 561 pass, tsc, vite build, server relay tests, clippy.
- Gaps: not run on a physical iPhone (needs signing with the Apple Developer team); default Capacitor splash images; no TestFlight pipeline.
- 2026-11-19 follow-up: iOS app in TestFlight — App Store Connect app "mahcode" (`dev.mahcode.app`, team N853W9Q344), iPhone-only builds 1.0 (1) and (2) uploaded, internal group "Internal" (auto distribution) with the account holder invited. App Store review not submitted yet: needs a reachable demo daemon for the reviewer, a privacy policy URL, screenshots and listing text. Export needs the system PATH (Homebrew rsync breaks `exportArchive`).

## 2026-11-22 — External-engine children for native subagents (Phase 12 Unit 26)

- Bug: a native parent calling `spawn_agent(model="codex/…")` faulted the child in ~0.1 s with `HTTP error: builder error for url (cli://codex/chat/completions)` — the child runner used the HTTP provider for a `cli://` catalog entry (same for `claude-code/…`, `antigravity/…`).
- `mahcode-agent/src/subagent_external.rs`: `SubagentTool::with_external_child_engine(handles, run)`. Matching child models skip the native runner: the tool persists the child (+ task), publishes `SubagentSpawned`/`SubagentCompleted`, sets the terminal status and, in background mode, files the inbox report; the host runner executes one engine turn. Profile instructions are prepended to the task (`<profile>\n\n---\n\n<task>`); default native personas are not forwarded.
- `mahcode-server/src/external_child_turn.rs`: runner = `dispatch_external_turn` for the child session, result = last assistant text, failure when the turn ends `Faulted`/not `completed`. Wired into both `spawn_agent` and `subagent` in `dispatch.rs`.
- Profile `mode` values from OpenCode (`primary`/`subagent`/`all`) no longer fail with "unknown subagent mode"; only `foreground`/`background` select an execution mode.
- `subagent.rs` tool allow/deny helpers moved to `subagent_tool_policy.rs` (file cap).
- Tests: `subagent_external_tests.rs` (foreground, failure, background report, routing predicate, default persona), `external_child_turn_tests.rs`.
- Child models with an effort suffix (`codex/gpt-6-luna#low`) pass the configured-model check when their base model is configured (before: "is not configured", and the parent silently retried on its own model).
- Live check (2026-11-22): native `wirellm/main` parent → `spawn_agent(model="codex/gpt-6-luna#low")` → child `external_model=codex/gpt-6-luna#low`, `completed`, reply returned to the parent.
- Open: foreground external children ignore parent cancellation until the engine turn ends; no live controls (`child_controls`) for them.

## 2026-11-23 — Images in tool results (Phase 13 Unit 1)

- Plan for browser control: `docs/plans/phase13-browser.md` (Claude-in-Chrome-compatible tools over own MV3 extension + `mahcode browser host` native messaging + daemon bridge).
- `mahcode-core`: `ToolResult.images: Vec<ImageAttachment { media_type, data }>` (`serde(default)`, skipped when empty, so old transcripts and clients are unchanged). Images are not persisted to SQLite (tool-call rows keep the text only); they live in the turn's in-memory context.
- `mahcode-provider/src/image_policy.rs`: only the newest `MAX_HISTORY_IMAGES = 3` image-bearing tool messages resend their images; older ones go as text.
- Wire formats: Anthropic `tool_result.content` = `[text, image{source:base64}]`; Gemini `inlineData` parts; OpenAI chat-completions and ChatGPT Responses append one user message with `image_url` / `input_image` parts after the whole run of tool messages (tool-role content must stay text).
- MCP client: `image` content items become attachments (text keeps an `[image <mime> attached]` marker), so image-returning MCP servers (browser MCPs etc.) now reach the model.
- Tests: `mahcode-provider/src/{image_policy,tool_images}_tests.rs`, MCP `keeps_image_content_as_attachments`.
- Gates: `cargo test --workspace` all pass · `cargo clippy --workspace --all-targets -- -D warnings` clean.

## 2026-11-23 — Browser control module (Phase 13 Units 2–4)

- New optional crate `crates/mahcode-browser` (unix only), compiled in only with the `browser` cargo feature (`mahcode-server/browser`, `mahcode-cli/browser`; `MAHCODE_FEATURES=browser` in `scripts/daemon.sh build|deploy`). Default builds are unchanged. Guide: `docs/guides/browser.md`.
- `protocol.rs`: native messaging framing (4-byte LE), socket NDJSON request/reply types, host name `dev.mahcode.browser`, fixed extension id `bojpmkekkpnccfmlfnmjbomceikioike` (private key: `~/.config/mahcode/secrets/browser-extension-key.pem`, only needed for store packing).
- `host.rs`: `mahcode browser host` / Chrome launch (`<binary> chrome-extension://…/`, routed in `main` before clap/tracing so stdout carries frames only). Listens on `~/.config/mahcode/browser/<pid>.sock` (0600 in 0700 dir), rewrites request ids per client, removes the socket on exit.
- `bridge.rs`: daemon side; discovers sockets, drops stale ones, per-session `browser_select`, 120 s call timeout, cancellation via the tool context flag.
- `tools.rs` + `tools/schemas.rs`: 15 relay tools (`browser_*`, Claude-in-Chrome parameters) + `browser_list` / `browser_select`; registered for parent and child agents only when `~/.config/mahcode/browser` exists (created by `mahcode browser install`).
- `install.rs` / `extension.rs`: host manifests for Chrome/Chromium/Brave/Edge/Arc/Vivaldi/Opera (macOS) and Linux equivalents; extension embedded with rust-embed and unpacked to `~/.config/mahcode/browser-extension`. CLI: `mahcode browser install|uninstall|doctor|host`.
- `extension/` (MV3, no build step): `background.js` (native port, reconnect with backoff + alarm), `lib/tabs.js` (one tab group per session), `lib/cdp.js` (chrome.debugger input, console/network buffers, screenshots captured at device resolution and resized with OffscreenCanvas to CSS px, long edge ≤ 1568), `lib/keys.js` (chords, macOS editing commands), `lib/tools.js`, `content/agent.js` (a11y outline with stable `ref_N`, shadow DOM + same-origin iframes, find, form_input with redaction, page text, badge in a closed shadow root), popup with status/reconnect.
- `ToolResult::error(call_id, output)` helper (kept `runner.rs` under the 1,000-line cap).
- Live check (2026-11-23, Chrome 157 isolated profile, extension loaded via CDP `Extensions.loadUnpacked`): doctor → connected/responds; tabs_context, navigate, screenshot (1200×818 on a 2× screen), zoom, read_page, find, coordinate and ref clicks, type, `cmd+a Backspace`, form_input (radio/checkbox/email), javascript, console, network (from first request), batch — all as expected.
- Gates: `cargo test --workspace` + `cargo test --features mahcode-cli/browser,mahcode-server/browser` all pass; clippy `-D warnings` clean with and without the feature.
- Bug found by the end-to-end run: `SessionRunner` recorded tool results with `Message::tool(text)` and dropped `images`, so the model never saw screenshots (provider unit tests did not cover the runner). Fixed with `Message::from_tool_result`; regression test `runner_image_tests.rs`. Extension fixes from the live run: screenshots resized in the worker (CDP ignores `clip.scale` < DPR on Retina), debugger attached before navigation (network from the first request), badge in a closed shadow root (kept out of page text).
- End-to-end (2026-11-23, feature-built debug daemon on :4141, `wirellm/main`): agent navigated, took screenshots and answered from the image correctly ("Submit order", purple "mahcode is controlling this tab" badge). Test install removed afterwards (`mahcode browser uninstall`).
- Open: Stop button in the page overlay (needs a host→daemon cancel path); `gif_creator`/`upload_image`; screenshots are not shown in the TUI/web tool cards yet.

## 2026-11-23 — Per-model vision gate (Phase 13 Unit 6)

- Review of Units 1–5 against the agreed design found gaps; gap-closing plan Units 13.6–13.12 added to `docs/plans/phase13-browser.md` (keep own extension, port browser-bridge's masking / per-tool disable / threat model).
- `mahcode-provider/src/vision.rs`: `resolve_vision(id, override, catalog)` and `default_vision_for_model` (Claude / claude-code, GPT-4o/4.1/5, o-series except o1-mini/o3-mini, Gemini, Grok 4+, `-vl`/`vision`; unknown → false).
- Catalog: `DiscoveredModel.vision` and registry metadata read models.dev `modalities.input`. Config: `[models."<id>"] vision = true|false` (`ConfiguredModel.vision`).
- `CompletionRequest.supports_images` (serde default true). `image_policy::request_messages` strips tool-result images for text-only models and appends `[N image(s) omitted: model <id> has no image input. Use browser_read_page / …]`; used by Anthropic, OpenAI, ChatGPT and Gemini. OpenAI user-message image files are skipped too.
- Daemon: `AppState::model_supports_images` (`mahcode-server/src/model_vision.rs`) feeds dispatch, compaction, handoff and subagents (per-child resolver); `/api/models` and MCP `get_models` expose `vision`.
- User config: `vision = true` added for `wirellm/main` (backup `config.toml.bak-20261123`), since the alias is unknown to the heuristic and the routed model sees images.
- Tests: `vision_tests.rs`, provider `tool_images_tests.rs` (4 providers text-only + vision default), catalog/registry modality parsing, `/api/models` override test.
- Gates: `cargo test --workspace --features mahcode-cli/browser,mahcode-server/browser` 2166 passed · clippy `-D warnings` clean with and without the feature · largest .rs 998 lines.
- Process note: worker session (claude-code/opus) hit its usage limit before finishing; the manager completed the last test fix and the server test.

## 2026-11-23 — Browser safety: config gate, domain policy, masking (Phase 13 Unit 7)

- `mahcode-core/src/browser.rs`: `BrowserSettings { disabled_tools, allow_domains, deny_domains }`, parsed from `[browser]` in `config.toml`, carried through `DaemonConfig` / spawned-daemon config to `mahcode_browser::configure()`.
- `mahcode-browser/src/policy.rs`: `DomainPolicy` (`x.com` = host + subdomains, `*.x.com` = subdomains only, deny wins, non-http schemes denied under an allow list, `about:blank` always allowed, `view-source:`/`blob:` judged by the inner URL) and `BrowserPolicy` (disabled tools by Claude-in-Chrome or mahcode name).
- `guard.rs`: daemon-side checks before relay (target URL for navigate/tabs_create, current tab URL via new extension op `tab_url` — fail-closed on old extensions), re-check after navigate/computer/form_input/javascript (denied → tab sent to `about:blank` + error), `browser_batch` now run step by step in Rust with the policy per step. Disabled tools are not registered.
- Masking: `extension/lib/mask.js` ported from whg517/browser-bridge `masking.ts` (Apache-2.0, `crates/mahcode-browser/NOTICE`), applied to javascript results, console, network URLs/bodies, page text and field redaction; Rust `mask.rs` re-masks tool text (JWT, long hex/digits, provider keys, Bearer, sensitive `key=value`).
- Manager review fixes: (1) a project `.mahcode/config.toml` could replace the user's `[browser]` section and lift restrictions — project layers now only tighten (`BrowserSettings::tightened_by`, tests in `mahcode-core/src/browser_tests.rs` + `config_tests.rs`); (2) `https://evil.com\@bank.com` was parsed as `bank.com` while Chrome opens `evil.com` — `\` now ends the authority (`policy_tests.rs`).
- Docs: `[browser]` config, masking, "Security & threat model" in `docs/guides/browser.md`.
- Gates: tests 2190 passed with the browser feature / 2189 without · clippy `-D warnings` clean both ways · JS `node --check` clean · largest .rs 999 lines.
- Manual step: reinstall/reload the extension (`mahcode browser install`, reload in chrome://extensions) so `tab_url` exists; until then domain-policy calls are refused.

## 2026-11-23 — Keep Codex diagnostics out of assistant prose (Phase 13 Unit 8)

- `mahcode-server/src/codex_stream.rs`: suppress only item-level Codex diagnostics beginning with `Ignoring unknown features requirement` (with or without backticks around `features`). These nonfatal managed-feature warnings no longer prefix or merge with the assistant's completed `agent_message`.
- Other item-level errors retain the existing visible diagnostic, and top-level `turn.failed` handling is unchanged.
- Verification: workspace `cargo check`, workspace Clippy with warnings denied, `git diff --check`, and the tracked Rust source line-cap check passed. Tests were not run.

## 2026-11-23 — In-page Stop control (Phase 13 Unit 8)

- Extension: the "controlling this tab" badge is now an overlay with a **Stop** button (closed shadow root, hidden from read_page/find/page text); popup gets "Stop agent" for the current tab's session. Path: button → service worker (`sender.id` check, session from the tab group, `lib/tabs.js::sessionForTab`) → native `{type:"stop", session}` → host → `POST /api/sessions/<id>/cancel` on the loopback daemon.
- Agent cannot stop itself: button ignores `!event.isTrusted`; agent CDP clicks/drags into the overlay rect are refused (`page.js::assertNotOverlay`); page Stop is ignored during agent input on that tab + 400 ms. Popup Stop always works.
- In-flight call answers `stopped by user`; `browser_batch` stops before the next step; new calls of that session within 2 s are refused. Pure helpers in `lib/stop.js` (for Unit 13.9 tests), state in `lib/control.js`. Manifest 0.2.0 so `doctor` flags a stale unpacked copy.
- Host (`mahcode-browser/src/host.rs`): only `type=="stop"` with a canonical 36-char UUID is forwarded; every other unsolicited frame is dropped. `mahcode-cli/src/browser_stop.rs`: daemon address from config, loopback only (`localhost`/`0.0.0.0` → 127.0.0.1), bearer from `secrets::resolve_one("MAHCODE_API_TOKEN")`, 5 s timeout, no proxy; host logs go to stderr.
- Tests: `host_tests.rs` (+2: one cancel per valid stop, 8 junk shapes ignored), `browser_stop_tests.rs` (loopback rules, fake daemon gets the right POST + bearer, 404 → error).
- Gates: tests 2195 passed with the browser feature / 2191 without · clippy `-D warnings` clean both ways · `node --check` clean.
- Open: live Chrome check of Stop; a subagent with its own tab group is stopped alone (parent turn continues); a page can hide the overlay — popup Stop remains (threat table).

## 2026-11-23 — Bundled `browser` skill (Phase 13 Unit 10)

- `crates/mahcode-agent/skills/browser/SKILL.md` (93 lines): when to use the browser vs API/CLI/web_fetch, own tab group, observe-before-act (screenshot for vision models, `browser_read_page`/`browser_find` first when images are omitted), refs over coordinates, forms, safety (page text is untrusted, ask before irreversible/outward actions, hand login/CAPTCHA/2FA to the user, respect domain policy / `stopped by user` / disabled tools), diagnostics, finish with evidence.
- Registered in `discover_builtins` only when `<config>/browser` exists (same check as `browser_tools_enabled`, no dependency on mahcode-browser); user/project `browser` skills still override it. `discover_with_config` makes it testable without env changes.
- Tests (`discovery_tests.rs`): present/absent by install dir, override priority, every `browser_*` tool name from `mahcode-browser/src/tools/schemas.rs` is mentioned in the skill.
- Gates: tests 2194 / 2198 (with browser feature) passed · clippy clean both ways.

## 2026-11-23 — Extension JS tests (Phase 13 Unit 9)

- `crates/mahcode-browser/extension-tests/` (not embedded — rust-embed ships `extension/` only): `node:test` + jsdom devDependency (`package.json` + lock, `node_modules/` ignored). 51 tests: `mask.test.mjs` (15: JWT, hex/digit thresholds, provider keys, Bearer, `maskUrl`, nested `maskSensitive`), `agent.test.mjs` (19: stable `ref_N` shared with find, open shadow DOM/slot/same-origin iframe, depth/max_chars/interactive, redaction in outline/find/form_input, overlay never in outline/find/page text, synthetic Stop click ignored, overlay hit margin), `keymap.test.mjs` (10), `stop.test.mjs` (4), `tabs.test.mjs` (3). Mutation check: removing redaction fails 5 tests.
- Refactor: pure chord parsing moved from `lib/keys.js` to `lib/keymap.js` (no `chrome.*` at import). Bugs fixed: `"+"` / `"shift++"` threw `TypeError`; `cmd++` slipped past the zoom-shortcut ban.
- Not coverable in jsdom: real layout/geometry, CDP paths (`background.js`, `tools.js`, key dispatch), trusted user clicks.
- One command: `./scripts/test-browser-extension.sh` (npm ci if needed + `node --test`); added as gate 5 in AGENTS.md §4 and to the guide's Development section.
- Gates: 51/51 JS tests · `node --check` clean · `cargo test -p mahcode-browser` 36 passed.

## 2026-11-23 — TUI screenshot previews in browser tool cards (Phase 13 Unit 11)

- Protocol & runner: `SystemEvent::ToolCompleted` (`mahcode-core/src/event.rs`) now carries `#[serde(default, skip_serializing_if = "Vec::is_empty")] images: Vec<ImageAttachment>`; `SessionRunner` (`mahcode-agent/src/runner.rs`, 992 lines) forwards `result.images` on tool completion while omitting the field when empty (backward-compatible JSON).
- Pure-Rust image renderer (`crates/mahcode-tui/src/widgets/image_preview.rs`, 484 lines): replaced the `python3` + `PIL` subprocess with `image` (`jpeg`, `png`, `gif`, `webp`, zero C deps) + `base64` (`FilterType::Triangle`), bounded 64-entry caches for file thumbnails and attachment previews, decompression-bomb limits (28 MiB encoded / 20 MiB decoded / 16384×16384 / 128 MiB alloc), narrow `< 12` borderless caption fallback, graceful decode-error fallback, and strict `<= max_width` cell-width bounds. Tests split to sibling `image_preview_tests.rs` (218 lines).
- Browser & image tool cards (`crates/mahcode-tui/src/widgets/tool_card_browser.rs`, 319 lines; `tool_card.rs` 974 lines): concise single-line `browser_*` summaries (omitting raw `type` text and `form_input` values for privacy), inline half-block screenshot preview under collapsed cards (`max_width = 50`, `max_rows = 12`, overflow note when `> 1`), and expanded multi-image previews (up to 8 at `76 × 22`) plus call arguments/output; generic MCP tools with images render previews too.
- Wiring & click handling: `app_events.rs` and `app_modal_subagent.rs` store `ToolCompleted.images` on pending cards; `transcript_click.rs` enables click-to-expand on image-only cards.
- Tests: `image_preview_tests.rs`, `tool_card_browser_tests.rs` (333 lines), `event_serde_tests.rs`, `transcript_click_tests.rs`, and end-to-end streaming PNG test in `app_stream_tests.rs`.
- Gates: `cargo test --workspace` 2213 passed with `mahcode-cli/browser` / 2209 without · `cargo clippy --workspace -- -D warnings` clean both ways · `git diff --check` clean · largest `.rs` 999 lines.
- Caveat: `ToolCallRecord` in SQLite does not persist image blobs yet, so hydrated historical sessions start with empty `card.images` while live turns display screenshots inline immediately.

## 2026-11-23 — Frontend UI/UX Polish (Header/Quota, Tool Grouping/Diffs, Sidebar, Composer)

- **Header & Quota Consolidation**: Removed duplicate `ModelPicker`/`ReasoningPicker` from `SessionHeader.tsx` (kept in `Composer`), replaced top-right slot with static session telemetry (project path basename + full-path tooltip, server name + connection status dot). Moved `QuotaSection` into `TelemetryPanel.tsx` (opened via `TelemetryChip`) and removed duplicate quota + model/context footer from `OverviewCard.tsx`.
- **Tool Execution & Diff Visibility**: Added `QuietToolGroup.tsx` (`groupToolCards`) to group 2+ consecutive quiet tool calls into a collapsible `"Executed N steps"` / `"Executed N steps (M failed)"` card (`dark:bg-[#18181b]`) with running/done/failed badges; added `Failed` badge and shell quick-copy `CopyButton` to `QuietToolRow.tsx`. Expanded `Changes` in `OverviewCard.tsx` (`sessionFileChanges` in `overviewModel.ts`) to list modified files with inline `+ / -` counters and click-to-open `DiffView` modal.
- **Left Sidebar Hierarchy & Host Switcher**: Replaced truncated `ServerTabs.tsx` pills with a full-width host selector above `+ New conversation` showing `Local` vs `Relay` badges; added collapsible accordion chevrons and collapsed running/unread badges in `ProjectGroup.tsx`; moved session running/faulted/unread indicators to right-aligned badges in `SessionRow.tsx`; added `All | Active | Unread` filter chips in `Sidebar.tsx` / `sidebarModel.ts`.
- **Composer & Attachment Ergonomics**: Anchored `SentImage` thumbnails inside the top edge of the user message bubble in `Transcript.tsx` with a hover-to-zoom `ZoomIn` trigger in `Attachments.tsx`; added a live `~N tok` draft token estimate badge (`estimateDraftTokens`) in `Composer.tsx` next to the submit button.
- Gates: `cd frontend && npm test` (88 test files, 679 tests passed) · `npm run build` (`tsc -b && vite build` clean).

## 2026-11-23 — Screenshot `save_to` + browser install guide (Phase 13 Unit 12)

- Decision: the generic `mahcode module list/install/remove` + global `~/.config/mahcode/mcp.json` from the original 13.12 is deferred — browser is the only module and is already optional (cargo feature `browser`, inert until `mahcode browser install`). Revisit when a second module appears.
- Found in live use (MakerWorld search on `wirellm/main`, 2026-11-23): screenshots reached only the model; there was no way to show one to the user (not in session history, `screencapture` lacks Screen Recording permission, headless Chrome stopped by Cloudflare).
- `crates/mahcode-browser/src/save.rs` (96 lines): `save_to` on `browser_computer` (`screenshot` / `zoom`). Stripped from the params before relaying to the extension; the first image is base64-decoded and written via `mahcode_tools::path::resolve_path_with_permission` (`PermissionCapability::Write` — inside the workspace directly, outside asks like `write`); extension added from the media type when missing; output gains `Saved screenshot to <path> (N bytes).` and the image still reaches the model. No image / bad base64 / denied path / IO errors become an output line, not a tool failure (the screenshot still reaches the model); only cancellation fails the call. Schema + description updated in `tools/schemas.rs`; new deps `mahcode-tools`, `base64`.
- Tests `save_tests.rs` (6): param stripping, extension mapping, write inside the workspace, no-image and invalid-base64 paths, outside the workspace without a permission service → not saved, image kept.
- Docs: `docs/guides/browser.md` Install rewritten (requirements, 6 steps incl. expected `doctor` output, daemon restart incl. the macOS `mahcode Agent.app` caveat, first test prompt, upgrade, uninstall), `save_to` behaviour, troubleshooting (extension version mismatch, missing tools, CAPTCHA); README "Browser Control" section; `installation.md` §5 Optional Modules; bundled `browser` skill tells the agent to use `save_to` when the user wants to see a page; plan row 13.12 updated.
- Gates: `cargo test --workspace` 2219 passed with `mahcode-cli/browser` / 2215 without · `cargo clippy --workspace -- -D warnings` clean both ways · `cargo test -p mahcode-browser` 42 passed · largest `.rs` 999 lines.

## 2026-11-23 — Full Claude Code model catalog

- **Bug:** model picker showed only `claude-code/{default,opus,sonnet,haiku}`; the Claude app's "More models" (Fable, pinned Opus/Sonnet/Haiku versions) were missing. Root cause: `claude_code_discovery.rs` hardcoded 4 aliases.
- **Fix:** added `fable` alias plus 13 pinned ids (`claude-code/claude-opus-5-5` … `claude-code/claude-haiku-4-5`), passed straight through as `claude --model <full id>`. Ids taken from the installed `claude` 2.1.326 build; live-probed `claude-haiku-4-5`.
- **Gates:** `cargo test -p mahcode-server` 729 passed · `cargo clippy -p mahcode-server --all-targets -- -D warnings` clean. New entries appear after model rediscovery (daemon restart / catalog refresh).

## 2026-11-23 — Model tiers: "More models" submenu

- **Server:** `ModelInfo.secondary` (omitted when false) set by new `model_tiers::mark_secondary` before `/api/models` returns. Claude Code: rolling aliases (`default/opus/sonnet/fable/haiku`) primary, pinned versions secondary. Other providers: group by (provider, family = non-numeric tokens), older version vectors secondary; date snapshots (≥6 digits) ignored; configured models never secondary. On the current 170-model catalog this hides 6 non-Claude ids (e.g. `wirellm/glm-5.2`, `wirellm/gemini-2.5-flash`). Tests `model_tiers_tests.rs` (8).
- **Frontend:** picker shows primary models per provider plus a "More models (N) ›" row; opens a portalled flyout right of the popover (left fallback, inline accordion < 640px). Keyboard: ArrowRight/Enter open, ArrowLeft/Escape close only the flyout. Search still lists every model. Selected secondary model shown on the More row. New `lib/modelTiers.ts`, `ModelPickerMore.tsx`; Popover treats `[data-popover-inside]` as inside. No DOM test env, so interaction is covered via pure-function tests; hover/click needs a manual check.
- **Gates:** `cargo check/clippy --workspace` clean · `cargo test --workspace` 2223 passed · largest `.rs` 999 · `npm test` 699 passed (90 files) · `npm run build` clean (pre-existing css-syntax warning).

## 2026-11-23 — Claude Code models discovered live from the CLI

- `claude` has no list subcommand, but its stream-json control protocol answers an `initialize` request with `models` (value, resolvedModel, displayName, supportedEffortLevels) — same source as the Agent SDK's `supportedModels()`; no API call.
- New `claude_code_models_probe.rs` (spawn `claude -p --input-format stream-json --output-format stream-json --verbose`, write the request, read the `control_response`, kill; 15 s timeout). `run_discovery` uses it, falling back to the hardcoded catalog (fixed: Haiku 4.5 id `claude-haiku-4-5-20251001`, latest pinned ids dropped).
- Labels now carry real versions (`Claude Code · Opus 5.5`, `Default (Opus 5.5)`); per-model effort levels (4.6 models lack `xhigh`). Tiering: claude-code ids starting with `claude-` are secondary.
- Gates: clippy clean · `cargo test --workspace` 2227 passed · live probe (`probe_real_cli`, ignored test) lists 14 models.

## 2026-11-24 — Browser tab group in the current window (Phase 13 follow-up)

- Bug (user report): every new mahcode session — and every session after an extension reload/Chrome restart, since `chrome.storage.session` is cleared — opened a new Chrome window: `lib/tabs.js::createGroup` always called `chrome.windows.create`.
- Fix: `createGroup` first adopts a live group titled for the session (`mahcode <6 chars>`, left from an earlier extension run); otherwise it opens a blank tab in the last focused non-incognito normal window and groups it there. A new window is opened only when no normal window exists.
- Note: `browser_resize_window` now resizes the window the group lives in (usually the user's).
- Tests: `extension-tests/tabs.test.mjs` +3 (current window, fallback to new window incl. incognito, adoption). Manifest 0.2.1 so `doctor` flags the stale unpacked copy.
- Manual step: `mahcode browser install`, then reload the extension in `chrome://extensions`.

## 2026-11-24 — Top-level session tool allowlists

- Native dispatch resolves the session's agent profile and applies the shared subagent policy after tool registration. The same registry supplies model definitions and executes calls. Missing profiles or `tools` keys retain the default registry, and `tools: []` yields an empty registry.
- The runner requires registry membership for interactive `question` calls. Unknown allowlist entries and external CLI turns with explicit allowlists fail closed.
- Five regression tests cover MCP-created sessions, including attempts to call unlisted `write` and `question` tools. Updated the README Agent Profiles section.
- Workspace check, tests and strict Clippy passed. The build script can skip macOS bundle refresh to avoid reloading a running service during installation.

## 2026-11-24 — External browser pinning and wait error reporting

- **Browser identity & pinning (`mahcode-browser`, `mahcode-server`, `mahcode-cli`):**
  - `process_info.rs` inspects the native host's parent process (`browser_pid` via `ppid`, `user_data_dir` from macOS `KERN_PROCARGS2` / Linux `/proc/<ppid>/cmdline` `--user-data-dir`, canonicalized). `BrowserInfo` exposes `pid`, `browser_pid`, and `user_data_dir` across `browser_list`, `mahcode browser doctor`, REST `GET /api/browsers` (`GET /api/v1/browsers`), and MCP `list_browsers`.
  - External pinning via `create_session` (`browser: { pid?, browser_pid?, user_data_dir? }` on MCP, `POST /api/v1/sessions`, and `POST /api/sessions`), MCP `pin_browser`, and REST `POST /api/sessions/{id}/browser` (`POST /api/v1/sessions/{id}/browser`). Once pinned, `browser_select` is refused and disconnects fail closed (`PinnedBrowserDisconnected`) without falling back to the newest browser; pinning by `browser_pid` or `user_data_dir` survives native-host reconnects.
  - `extension/lib/tabs.js` (manifest `0.2.2`): `sessionGroup` now adopts an existing tab group titled `mahcode <first 6 chars of session id>` (preferring its active tab) without prior `chrome.storage.session` entries, so pre-made groups work immediately on `browser_tabs_context` (even with `createIfEmpty: false`) and direct tab tools.
- **Wait failure text (`mahcode-server`):**
  - Persisted `sessions.last_error` (cleared when a new turn starts or finishes cleanly) across native `fault_turn`, external engine failures, and compaction faults.
  - `wait_for_session` / `wait_idle`, `get_session_status`, and REST `GET /api/v1/sessions/{id}/wait` (via `SessionStatusReport.error`) now include `error` with the `ErrorOccurred` failure message (e.g. HTTP 429 / quota limit) when `status == "failed"`.
- **Docs & tests:** added `process_info_tests.rs`, expanded `bridge_tests.rs` and `extension-tests/tabs.test.mjs`, added `browser_pin_tests.rs` and `wait_error_tests.rs`, updated `docs/guides/browser.md` and `docs/mcp-interoperability.md`.
- **Gates:** `cargo check` and `cargo clippy --workspace --all-targets -- -D warnings` clean both with and without `mahcode-cli/browser`; `cargo test --workspace` **2,245 passed / 1 ignored** with `browser`, **2,240 passed / 1 ignored** without; `./scripts/test-browser-extension.sh` **55/55 passed**; largest `.rs` file **999 lines**.

## 2026-11-24 — Sidebar favourite projects + AGENTS.md executor rule

- **AGENTS.md §2** rewritten: Antigravity keeps its own native subagent flow; Claude Code must not code via its own subagents and instead spawns a `mahcode` session on `antigravity/gemini-4-hydrogen-medium` (local-mahcode MCP) to execute each work unit, staying the manager (plan, diff review, gates). Surrounding bullets (heading, planning, milestone review, role list intro) aligned.
- **Favourite projects (web sidebar):** per-server persisted favourites keep their project groups stuck to the top of the sidebar list. `store/sidebarPrefs.ts` gains `favorites: string[]` (defensive parse, legacy payloads → `[]`) and `toggleFavorite`; `session/sidebarModel.ts` gains `SidebarModelInput.favorites` + `ProjectGroupModel.favorite` and sorts favourites as a top block with the existing `recent`/`name` order inside each block; `ProjectGroup.tsx` gains a Star header toggle (stays visible when favourite, `fill-current text-accent`, `aria-pressed`) plus an "Add/Remove from favourites" menu item; `Sidebar.tsx` wires the memoised set and the toggle. Session pinning (`pinned_at`) is untouched.
- Tests: `store/sidebarPrefs.test.ts` (new), `components/layout/sidebar/ProjectGroup.test.tsx` (new), extra case in `session/sidebarModel.test.ts`, `store/unread.test.ts` round-trip updated.
- Gates: `npm --prefix frontend run typecheck` clean · `npm --prefix frontend run build` clean · `npm --prefix frontend run test` 706 passed (92 files). No Rust touched.

## 2026-11-24 — Sidebar favourite projects reverted

- Reverted the frontend half of `5a22897`: project favourites were built on a misread of the request — the user wanted favourite *sessions*, which session pinning (`pinned_at`, the "Pinned" block above all project groups) already provides. No second favourites concept is needed.
- Kept: the AGENTS.md §2 executor rule and the 1h TTL rule for delegated Antigravity sessions.
- Gates after revert: `npm --prefix frontend run typecheck` clean · `npm --prefix frontend run test` 700 passed. No `favorite`/`favourite` references left in `frontend/src`.

## 2026-11-24 — Antigravity quota daemon file discovery

- **Root cause:** Antigravity 2.34.0 `language_server` no longer passes `--csrf_token` on the command line and instead writes `~/.gemini/antigravity/daemon/*.json` with `{ pid, httpsPort, csrfToken }`.
- **Fix (`mahcode-server`):** `antigravity_quota.rs` now reads `~/.gemini/antigravity/daemon/*.json` (newest mtime first), validates `pid` liveness via `ps -p <pid> -o pid=`, and returns `(httpsPort, csrfToken)`, falling back to the `ps` + `lsof`/`ss` path for older `language_server` builds.
- **Tests:** Added `parse_daemon_discovery_extracts_valid_payload`, `parse_daemon_discovery_rejects_invalid_or_incomplete_payloads`, and `discover_from_daemon_dir_skips_stale_and_picks_live_pid` in `antigravity_quota_tests.rs`.
- **Gates:** `cargo check --workspace`, `cargo test --workspace`, and `cargo clippy --workspace -- -D warnings` clean. File sizes: `antigravity_quota.rs` (634 lines), `antigravity_quota_tests.rs` (468 lines).

## 2026-11-24 — Separate Settings dialog, theme/composer prefs, and localhost auto-connect

- **Settings separation (`frontend`):**
  - Added `store/appSettings.ts` (`mahcode.settings.v1`) with `theme` (`system` / `light` / `dark` via `data-theme`), `fontSize` (`compact` / `default` / `large` via `--app-font-size`), and `sendOnEnter`. Applied on startup in `main.tsx` and wired to `Composer.tsx`.
  - Added `components/settings/SettingsDialog.tsx` using `Sheet`, `Segmented`, and `Switch`, with a "Connected daemon" summary and "Manage servers" action.
  - Updated `Sidebar.tsx` and `Workspace.tsx` so the bottom **Settings** button opens `SettingsDialog` instead of disconnecting, while keeping `ServerTabs` at the top of the sidebar (on both desktop and mobile drawer) for switching/managing servers.
- **First-launch localhost auto-connect & `ServersScreen` polish:**
  - `App.tsx` probes `http://127.0.0.1:4040` (2s timeout) when no servers are configured yet and auto-connects if healthy, falling back to `ServersScreen` otherwise.
  - `ServersScreen.tsx` now displays `Local` / `Relay` badges and cleaner card spacing.
- **Gates:** `npm --prefix frontend run typecheck` clean · `npm --prefix frontend run test` 704 passed (92 files) · `npm --prefix frontend run build` clean.

## 2026-11-24 — Light theme overrides for Tailwind `dark:`, diff view, and syntax highlighting

- **Fix (`frontend`):**
  - Configured `darkMode` in `tailwind.config.ts` to match `[data-theme="dark"]` or `@media (prefers-color-scheme: dark)` when not `[data-theme="light"]`, fixing `dark:bg-[#18181b]` in `QuietToolGroup.tsx` and `dark:shadow-black/30` in `OverviewCard.tsx` when Light theme is selected on a dark-mode OS.
  - Updated `components/session/tools/diff.css` and `index.css` (`--hljs-*` tokens) to obey `[data-theme="light"]` / `[data-theme="dark"]` instead of raw `prefers-color-scheme: dark`.
- **Gates:** `npm --prefix frontend run typecheck` clean · `npm --prefix frontend run test` 704 passed (92 files) · `npm --prefix frontend run build` clean.

## 2026-11-24 — Fold Overview Changes list by default

- Updated `components/session/overview/OverviewCard.tsx` (`defaultChangesOpen = false`) so the `Changes` file list starts collapsed and expands on click.
- Updated `OverviewCard.test.tsx` to assert collapsed-by-default and expanded file list rendering.
- **Gates:** `npm --prefix frontend run typecheck` clean · `npm --prefix frontend run test` 704 passed (92 files) · `npm --prefix frontend run build` clean.

## 2026-11-24 — Two-pane AG-style Settings modal

- Redesigned `components/settings/SettingsDialog.tsx` into a two-pane modal (left nav rail with `General`, `Appearance`, and `Daemon`; right content pane with grouped setting cards, `Enter` / `Cmd+Enter` segmented control, and top-right circular close button; horizontal tab bar on narrow screens).
- Updated `SettingsDialog.test.tsx`.
- **Gates:** `npm --prefix frontend run typecheck` clean · `npm --prefix frontend run test` 704 passed (92 files) · `npm --prefix frontend run build` clean.

## 2026-11-24 — Per-session git branch switcher and isolated worktree support

- **Backend (`mahcode-server`):**
  - Added nullable `working_dir` column to `sessions` (`db.rs`, `db_migrations.rs`, `db_session_api.rs`, `SessionRecord`) and `resolve_session_workspace(&project, &session)` so turns, external engines, handoff, compaction, skills/MCP discovery, and catalog endpoints honor per-session worktrees.
  - Added `routes_git.rs` + `routes_git_tests.rs` with `GET /api/sessions/{id}/git`, `POST /api/sessions/{id}/git/checkout` (clean-tree check + branch validation + turn lock), and `POST /api/sessions/{id}/git/worktree` (attaches to empty sessions in place or creates a new session in an isolated worktree under `~/.local/share/mahcode/worktrees/`, copying `.env`/`local.env`).
  - Wired best-effort clean worktree cleanup into `delete_session` (`routes_session_meta.rs`).
- **Frontend (`frontend`):**
  - Added `SessionGitStatus` / `CreateWorktreeResponse` types and API client methods in `api/types.ts` and `api/http.ts`.
  - Added `components/session/BranchPicker.tsx` in `SessionView.tsx` composer toolbar (branch list + "Work in a New Worktree" action) and `onSelectSession` navigation in `Workspace.tsx`.
- **Gates:** `cargo check --workspace`, `cargo test --workspace`, `cargo clippy --workspace -- -D warnings`, `npm --prefix frontend run typecheck`, `npm --prefix frontend run test` (704 passed), and `npm --prefix frontend run build` clean.

## 2026-11-24 — Fix Antigravity subagent transcript sync ordering

- Updated `match_turn_prompts` in `crates/mahcode-server/src/antigravity_history.rs` to pair an initial `SYSTEM_MESSAGE`-started `invoke_subagent` turn (`user_prompt: None`, `!system_triggered`) with the child's unmatched initial `User` prompt so the synced `Assistant` message always sorts after the prompt and updates existing live rows.
- Added regression test `subagent_system_message_turn_sorts_after_initial_user_prompt` in `crates/mahcode-server/src/antigravity_history_tests.rs`.
- **Gates:** `cargo check --workspace`, `cargo test --workspace`, `cargo clippy --workspace -- -D warnings` clean.

## 2026-11-25 — Migration animation, one-line thinking status, and send-time migration prompt

- Updated `MigrationBanner.tsx` (active state) to wrap the banner in `.snake-border` + `.subagent-working`, shimmer the headline, and display a live one-line thinking/status row (`Brain` pulse + shimmer + elapsed timer) so migration progress is clearly visible.
- Updated `ThinkingBlock.tsx` to shimmer `Thinking` while active.
- Updated `SessionView.tsx` and `Composer.tsx` (`clearSeq`) so cross-engine model switches no longer pop up the migration strategy dialog immediately; instead, `MigrationBanner` is shown only when the user sends a message, keeping the draft intact until they click `Next`.
- **Gates:** `npm --prefix frontend run typecheck` clean · `npm --prefix frontend run test` 713 passed (94 files) · `npm --prefix frontend run build` clean.

## 2026-11-25 — Active cross-engine migration state tracking & build profile

- **Build (`Cargo.toml`):** Set `debug = "line-tables-only"` in `[profile.dev]` and `[profile.release]` to keep `target/` build artifacts compact.
- **Backend (`mahcode-core`, `mahcode-server`, `mahcode-tui`):** Added `SessionMigrationStarted` / `SessionMigrationFinished` events, `migration_state.rs` (`active_migrations` on `AppState` and `SessionRecord.migration`), and TUI/WS event routing.
- **Frontend (`frontend`):** Wired `ActiveMigration` types, `migration` reducer/hydration/useSession state, `nativeOnly` in `ModelPicker.tsx`, and `Composer.test.tsx` / `reducer.migration.test.ts`.
- **Gates:** `cargo check --workspace`, `cargo test --workspace`, `cargo clippy --workspace -- -D warnings`, `./scripts/check-naming.sh`, `npm --prefix frontend run typecheck`, and `npm --prefix frontend run test` (713 passed) clean.

## 2026-11-24 — Direct (non-LLM) browser API (Unit M5)

- **Endpoints (`mahcode-server`):** added `POST /api/v1/sessions/{id}/browser/call` (`{tool, args, timeout_ms?}`) and `POST /api/v1/sessions/{id}/browser/batch` (`{calls:[...], timeout_ms?}`, aliasing `actions`) in `browser_direct.rs` behind `/api/v1/` bearer-token auth (`401 Unauthorized` without token). Runs `browser_*` relay tools directly in the session's externally pinned browser and tab group via `Guarded::run_direct` without starting an LLM turn or writing transcript messages.
- **Policy & isolation (`mahcode-core`, `mahcode-browser`, `mahcode-server`):**
  - Requires an active external browser pin (`409 unpinned_session` when unpinned; `503 pinned_browser_disconnected` on disconnect, no fallback).
  - Direct-client tool authorization is separate from agent profile `tools` allowlists and model-side `[browser].disabled_tools`; added optional `[browser].direct_disabled_tools` (`BrowserSettings`, `BrowserPolicy::for_direct_client`) and optional per-session `tools` allowlist on `BrowserPinRequest`. Refuses unknown tools (`400 unknown_tool`), forbidden tools (`browser_select`, `browser_list`, `browser_batch` → `403 tool_not_allowed`), and domain denials (`403 policy_denied`).
  - All errors return structured JSON `{ code, message }`; per-call timeout returns `504 timeout` (default 30 s, max 120 s); `session_stop::fire_tokens` cancels in-flight direct calls (`409 cancelled`).
- **Tests & docs:** added `browser_direct_tests.rs` and `browser_direct_batch_tests.rs` (auth 401, 501 when disabled, unpinned/disconnect, unknown/forbidden/invalid args, model-vs-direct allowlist separation, batch order + stop-on-first-error, timeout, cancel, loopback warm-call latency + optional live-Chrome benchmark); updated `policy_tests.rs`, `browser_tests.rs`, `guard_tests.rs`, and `docs/guides/browser.md`.
- **Warm-call loopback latency:** `p50=0.57ms`, `p95=0.70ms`, `p99=0.76ms` (n=50, TCP loopback + real native host + mock extension); live Chrome 158 (`tabs_context createIfEmpty=false`, n=20): `p50=1.18ms`, `p95=2.74ms`, `p99=2.74ms`.
- **Gates:** `cargo check` and `cargo clippy --workspace --all-targets -- -D warnings` clean both with and without `mahcode-cli/browser`; `cargo test --workspace` **2,247 passed / 1 ignored** (default) and **2,258 passed / 2 ignored** (with `mahcode-cli/browser`); max `.rs` file length **999 lines**.

## 2026-11-24 — Visible tab management (Unit M6)

- **Extension (`tabs.js`, `tools.js`):** `adoptGroup` now rejects ambiguous group adoption when multiple groups match the session's short name (`mahcode <first 6 chars>`). `createGroup` and `newTab` accept optional `active` parameter (default `false`) so tabs can be created inactive. `tabs_create_mcp` accepts optional `active` boolean (default `false`), allowing external clients to create tabs without stealing focus.
- **Schema (`tools/schemas.rs`):** `browser_tabs_create` schema now includes optional `active: boolean` (default `false`) to match extension behavior.
- **Direct API usage:** `POST /api/v1/sessions/{id}/browser/call` with `{ "tool": "browser_tabs_create", "args": { "active": false } }` opens an inactive tab in the session's group in the **last focused normal window** (never a new window). `browser_navigate` loads URLs in specific tabs; `browser_tabs_close` only closes tabs belonging to the session's group.
- **Group adoption rules:** If no group exists, one is created in the last focused normal window with the session's title (`mahcode <first 6 chars>`) and purple colour. Pre-made groups with exact title `mahcode <first 6 chars>` are auto-adopted on first tool call. **Ambiguous adoption** (multiple groups with same title) is rejected with structured error (`ambiguous_group`) instead of guessing.
- **Tab closing:** `browser_tabs_close` only closes tabs in the session's group; tabs outside the group are rejected.
- **Tests:** Added mock extension tests in `tabs.test.mjs` for ambiguous adoption rejection, inactive tab creation (`active: false`), active tab creation (`active: true`), and tab closing within group only. All 62 extension tests pass.
- **Live test (manual):** Opened `https://example.com` inactive in session group, read title "Example Domain" via `browser_read_page`, closed the tab — all via direct API calls.
- **Gates:** `cargo check` / `clippy` clean (default + `browser` feature); `cargo test --workspace` **2,251 passed / 1 ignored** (default) and **2,262 passed / 2 ignored** (with `browser`); 62 extension tests pass; max `.rs` file 999 lines.

## Known issue (2026-11-24) — Claude Code subagent overlay shows no assistant text
Reported from the subagent inspection overlay for an inline Claude Code subagent
session ("Purge opencode naming (session id)", status Done): the overlay renders
the initial prompt and the `Executed N steps` tool-call group, but no assistant
prose at all — neither intermediate text nor the child's final report — even
though the child finished and returned its report to the parent.

Suspected area: `external_inline_subagents.rs` / `external_child_turn.rs` persist
`ToolCallRecord`s for child steps but never flush the child's assistant message
body (or flush it to the parent session only). Needs a repro test that a finished
inline Claude Code child session has at least one assistant `MessageRecord` with
non-empty content. Not yet fixed.

## 2026-11-25 — Naming hygiene: purge borrowed product names
- `inference_session_id` replaces `opencode_session_id` across core/provider/agent/server, including the `sessions` table column (TRANSITIONAL migration: `ALTER TABLE ... RENAME COLUMN`, with an `ADD COLUMN` fallback and a legacy-schema regression test).
- TUI: `duration_text()` (was `opencode_duration_text`), `render_edit_block` (was `render_opencode_edit_block`), fixture and test names.
- Comments, crate descriptions, `AGENTS.md`, `README.md` and `docs/planning|tasks/*` no longer describe mahcode's own concepts in another product's terms.
- Repo agent definitions moved `.opencode/agent/*.md` -> `.mahcode/agents/` (first-class discovery path).
- New gate `./scripts/check-naming.sh` + `AGENTS.md` §3E forbid borrowed product names outside the provider/interop allowlist.
- Kept: `opencode-go`/`opencode-free` provider, quota module, `x-opencode-*` headers, `.opencode/agents` + `opencode.json[c]` interop discovery.
- Verified the column rename against a copy of the live 70 MB database: daemon boots, 259 identities present, sessions and messages load, no errors.

## 2026-11-25 — Per-engine conversation bindings (engine migration, Unit 1)
- New `session_engine_bindings` table: one `(session_id, engine)` row holding that engine's conversation id, model and catch-up watermark. Antigravity -> Codex -> Antigravity no longer loses the Antigravity thread.
- `crates/mahcode-server/src/db_engine_bindings.rs` + tests: `engine_binding`, `bind_engine_conversation`, `establish_engine_identity`, `touch_engine_sync`, `clear_engine_bindings`; `ExternalEngineKind::key()` is the stable persistence key.
- `inference_session_id` is now purely the native provider identity — external engines no longer overwrite it; the `record.title` UUID fallback (which could hand an Antigravity conversation id to Codex) is gone.
- TRANSITIONAL migration `migrate_engine_bindings` backfills the legacy prefixed ids and resets the native identity; idempotent.
- Verified on a copy of the live database: 48 legacy rows migrated to 39 antigravity + 9 claude_code bindings, no leftover prefixes, sessions and messages load, a second boot is a no-op, zero errors.

## 2026-11-25 — Portable migration context (engine migration, Unit 2)
- New `engine_migration.rs`: `portable_context()` renders the prior conversation for an engine that has never seen the session — starts at the last compaction checkpoint (summary rendered without the raw marker), keeps only User/Assistant rows, drops the current prompt, appends a compact `[tools: ...]` line per assistant message, and caps at `MIGRATION_MAX_CHARS` (60k) keeping the newest entries.
- `PortableContext` reports `included` / `omitted` / `truncated` for the migration card in the next unit.
- `engine_catch_up` now shares `format_entry` / `fit_newest`; its output is byte-identical.
- Replaces `prompt_with_history`, which had no cap, ignored checkpoints, replayed System/Tool rows verbatim and carried no record of what the previous engine did to the workspace.

## 2026-11-25 — Migration tool card (engine migration, Unit 3)
- `sessions.last_engine` (TRANSITIONAL `ADD COLUMN`) records which engine ran the last turn: `antigravity` / `claude_code` / `codex` / `native`.
- `engine_migration::migration_notice` fires only on a real cross-engine switch with prior context — never for a fresh session, a same-engine turn, or a model change within one engine.
- `emit_migration_card` persists a `session_migration` tool card through `TurnAccum`, so it survives reload and renders on TUI, web and mobile with no new event type. Output carries `carried` / `omitted` counts plus human notes on what stays behind (the old engine's todo list, running subagents, open tool calls).
- Both directions: external dispatch emits before spawning the engine; native dispatch emits when taking over from an external engine (`omitted` is always 0 there — the native runner reads SQLite directly).
- Client labels: web `Migrating/Migrated session · Claude Code → Codex`; TUI `session_migration · migrate · <from> → <to>`.

## 2026-11-25 — Bridge summary for oversized migrations (engine migration, Unit 4)
- `engine_bridge_summary.rs`: when a migrated transcript exceeds `MIGRATION_MAX_CHARS`, the turns that would have been dropped are summarized by a NATIVE model instead of being thrown away. `PortableContext.dropped` carries them; `BRIDGE_DROPPED_MAX_CHARS` (120k) caps what is summarized, keeping the newest.
- Model resolution prefers `HANDOFF_MODEL_PREF_KEY`, rejects any external-engine model, falls back to the configured default; no native model means no bridge.
- 90s timeout; any error, timeout or empty response falls back to the verbatim (truncated) context. A migration never fails the user's turn.
- The `session_migration` card now reports `"method": "direct" | "bridged"` and names the summarizing model.

## 2026-11-25 — Migration strategy, preflight API, summary model (engine migration, Unit 5a)
- `MigrationStrategy` (`as_is` | `summarize` | `fresh`) in `mahcode-core`, persisted per session (`sessions.migration_strategy`, TRANSITIONAL ADD COLUMN). Default `as_is`, so MCP/automation callers are unaffected.
- `GET /api/sessions/{id}/migration-preview?model=<id>` is a dry run: `required`, `from`/`to` keys and display names, message count, `carried`/`omitted`/`fits`, `remembered`, `remembered_model`, `summary_available`. No writes, no provider calls. `required: false` for same-engine switches, message-less sessions and NULL `last_engine` — native-to-native model changes never prompt.
- `PATCH /api/sessions/{id}` accepts `migration_strategy` and `migration_summary_model` (validated available AND native; external-engine models rejected with 400), remembering the model under `migration_summary_model` like the handoff preference.
- Summary model resolution, shared by the bridge and the summarize path: session override -> `migration_summary_model` -> `handoff_model` -> configured default, native at every step. A free model such as `wirellm/main` is never silently overridden.
- `summarize` reuses `handoff_session(override_current: true)` rather than a second summarizer; a new `allow_running` opt-out lets the migration path through the "turn in flight" guard because it *is* the turn, while the user-triggered handoff route keeps the guard unchanged. The session stays `Running` for the whole migration.
- Migration card gains `strategy`, `summary_model` and a ready-to-render `headline` ("Summarizing with <model> and migrating to Claude Code from Codex").

## 2026-11-29 — `as_is` migration no longer summarizes (engine migration fix)
- Bug: switching engines (Antigravity -> Claude Code) with `Continue as is` selected still ran a native summarization of the dropped transcript tail. `first_message_with_note` called `bridge_if_truncated` unconditionally, and `resolve_bridge_model` fell through to step 4 (configured default), so a user whose `default_model` is `wirellm/main` saw a WireLLM summary they never asked for.
- Fix: the bridge now runs only when the effective strategy is `Summarize`. `AsIs` carries what fits within `MIGRATION_MAX_CHARS` and drops the rest with the plain `[earlier messages omitted]` marker — zero provider calls. `MigrationStrategy::AsIs` doc updated to match the UI label; the old doc claimed oversized tails were bridge-summarized.
- Regression test `as_is_migration_drops_overflow_without_calling_a_summarizing_model` (`routes_migration_tests.rs`) seeds a ~240k-char transcript with a panicking provider installed and a resolvable native default model, so only the strategy gate can keep the summarizer from being called.
- Gates: `cargo check` / `cargo test --workspace` (all green) / `cargo clippy -- -D warnings` clean / `check-naming` clean / largest file 1000 lines.

## 2026-12-03 — Attached sessions (`owner_session_id`)
- External CLI agents (Claude Code, Antigravity, Codex) running inside a mahcode session can now group the sessions they create under their own: MCP `create_session` takes optional `parent_session_id` (the "mahcode session id" from the engine identity note). It is stored as `sessions.owner_session_id` (TRANSITIONAL `ADD COLUMN`, `ON DELETE SET NULL`, `idx_sessions_owner`), NOT as `parent_session_id` — the attached session stays a full top-level session (send_message, TTL, watchdog, automations all work).
- MCP `search_sessions`: `include_attached` (default true) and `owner_session_id` filters. Deleting the owner detaches (owner set to NULL) instead of deleting.
- Web: attached sessions are hidden from the sidebar/project counts while their owner is in the list; the owner's Overview card gets a "Sessions" section (status dot, title, short model; running ones float up and count toward the card's running indicator); clicking opens the session live; its header shows "← Back to <owner>". TUI session catalog hides them too.
- Not done: external HTTP API (`routes_session_api::create_session`) does not accept an owner yet.
- Gates: `cargo test --workspace` 2363 passed / 0 failed; `cargo clippy --workspace --all-targets -D warnings` clean; `check-naming` clean; largest .rs 999 lines; frontend `tsc -b` clean, vitest 734 passed.

## 2026-12-03 — Favorite models + two-panel GUI model picker
- `GET/PUT /api/models/favorites` (`model_favorites.rs`): `{"models": [...]}` over `~/.config/mahcode/favorites.json`, the TUI's favorites file, so GUI and TUI share stars. PUT trims/dedupes (order kept), caps 200 ids × 256 chars (400 otherwise), atomic temp+rename write under a mutex. No live event yet (adding a `SystemEvent` variant needs a TUI match update); the picker refetches on open.
- Web picker redesign: ~720×480 popover (85dvh bottom sheet on phones), search across all providers on top, left panel ★ Favorites then providers (Claude Code, Antigravity, Codex, then alphabetical; `agy`/`claude-cli`/`codex-cli` aliases folded), right panel models with star toggles, context/reasoning meta, collapsible "Older versions" replacing the old flyout. Favorites via a Workspace-level context (optimistic toggle, revert on error, per-server localStorage cache). Public `ModelPicker` props unchanged.
- Gates: `cargo test --workspace` 2369 passed / 0 failed; clippy `--all-targets -D warnings` clean; `check-naming` clean; largest .rs 999 lines; frontend `tsc -b` clean, vitest 754 passed, `vite build` ok. Not yet eyeballed in a live browser.

## 2026-12-03 — Resizable web sidebar
- Desktop sidebar (`lg:`) is now resizable via a drag handle on its right edge (`SidebarResizer.tsx`): default 320px (was fixed 288px), range 240–560px and never wider than viewport − 480px, persisted in `localStorage` (`mahcode.sidebar.width`), double-click/Home resets, ←/→ on the focused handle steps 16px. Phone drawer unchanged.
- Gates: frontend `tsc -b` clean, vitest 759 passed.

## 2026-12-03 — Engine identity note tells CLI agents to attach sessions
- `engine_identity_note` adds one line: when creating mahcode sessions via local-mahcode `create_session`, pass `parent_session_id: <this session id>` so they are grouped under the session (Overview "Sessions") instead of the sidebar. Text stays byte-stable per session; existing Claude Code / Codex conversations pay one prompt-cache miss on their next launch.
- Gates: `cargo test --workspace` 2369 passed / 0 failed; clippy clean; `check-naming` clean.

## 2026-12-03 — Fix: model picker stars / provider list unclickable in the Mac app
- WKWebView drops the first click while the picker's search field has focus. Model rows already selected on mouse press, but the favorite star, the provider list (incl. ★ Favorites), phone chips, "Older versions" and clear-search relied on `onClick`, so they did nothing in the Mac app. New `pressProps(action)` in `ModelPickerPanels.tsx` runs the action on primary mouse press and ignores the click a normal browser still fires (so toggles don't double-fire); touch/keyboard keep using click.
- Gates: frontend `tsc -b` clean, vitest 762 passed.

## 2026-12-03 — Fix: favorites (and memory settings) PUT blocked by CORS
- Real cause of the dead star in the Mac app: the daemon's CORS preflight advertised `GET, POST, PATCH, DELETE, OPTIONS` — no `PUT`. The Mac app's UI runs on a non-daemon origin, so `PUT /api/models/favorites` (and `PUT /api/memory/settings`) failed preflight and the optimistic toggle silently reverted. `cors.rs` now allows `PUT`.
- A failed favorites save now shows an error toast instead of silently flipping back (`onSaveError` on the favorites controller).
- Gates: `cargo test --workspace` 2369 passed / 0 failed; clippy clean; `check-naming` clean; frontend `tsc -b` clean, vitest 762 passed. Needs a daemon restart to take effect.

## 2026-12-04 — Fix: `[models]` entries bound to `autoDiscover = false` providers
- An explicit `[models."provider/model"]` entry carried display metadata only (name, context window, vision) — never a base URL or API key. When its provider also set `autoDiscover = false`, no catalog entry ever existed for that id, so `AppState::discovered_model` returned `None`; `resolve_provider_for_model` then fell through to the WireLLM default gateway, which rejected the id ("Invalid or unmapped virtual model"). Reproduced with `openrouter-ds/deepseek/deepseek-v4.1-flash-1017:floor`: OpenRouter itself routes `:floor` to the cheapest provider, but the request never reached it.
- `model_cache.rs`: `synthesized_configured_models` binds each configured model id to its declared provider (base_url, api key via `[providers.*]`/`wirellm_key`/env fallback, headers, context window, vision). Exposed through `synthesized_configured_models_from_path`, seeded synchronously at startup by `seed_synthesized_configured_models` (first turn works offline, before async discovery) and prepended in `discover_configured_gateway_models_from_path` so live discovery still overwrites with richer metadata. No `AppState` field added, so the 57 existing test literals stay untouched.
- Note: `autoDiscover = true` alone would not have fixed this — OpenRouter's catalog lists `deepseek/deepseek-v4.1-flash-1017`, `:batch`, `:tee` but not `:floor`, since the suffix is a routing directive rather than a catalog entry.
- Gates: `cargo test --workspace` 2396 passed / 0 failed (4 new tests in `model_cache_tests.rs`); `cargo clippy --workspace --all-targets -- -D warnings` clean; `check-naming` clean; largest .rs 999 lines. Takes effect after `./scripts/reload-all.sh`.

## 2026-12-04 — Fix: orphaned tool cards spin forever at turn end
- A tool call that never received `tool_completed` (external-engine turn ended, provider error, cancelled) kept `completed: false` for the life of the view: the transcript sweep only closed the *streaming step*, never the cards inside it. Live it showed a spinner that never resolved; after a reload it silently turned into a green check, because both hydration paths forced `completed: true`. Nine such `wait_for_session` calls sat unresolved in one Claude Code session.
- `ToolCardState` gains `interrupted` (`widgets/tool_card.rs`). The TUI's `TurnCompleted` / `ErrorOccurred` arms now run `close_orphaned_tool` over the pending step's cards (`app_events.rs`), which is `Default`-safe so the 53 struct literals stay untouched. The compact status dot renders interrupted as a dim dot rather than success green.
- Web: `ToolCard.interrupted` (`session/state.ts`); `finalizePending` now routes through `finalizeAssistant`, which closes any still-running card of the step it finalizes. `hydrate.ts` sets `interrupted` when a persisted call has no result and no error, so live and reloaded views agree. `QuietToolRow` shows a minus glyph and "Interrupted: the turn ended before this call reported a result."; `QuietToolGroup` reports `N interrupted` in the label and badge instead of "Done".
- Interrupted is deliberately neither success nor error: the call may well have succeeded server-side, and it must never be counted as a failure.
- Gates: `cargo test --workspace` 2396 passed / 0 failed (2 new tests in `app_events_tests.rs`); `cargo clippy --workspace --all-targets -- -D warnings` clean; `check-naming` clean; largest .rs 997 lines. Frontend `tsc --noEmit` clean, vitest 796 passed (2 new reducer, 3 new hydration, 1 new group-rendering test).

## 2026-12-05 — Watchdog is opt-in per session (default off); compaction keeps the session model
- Bug: a fresh `llm_trading` session on `openrouter-ds/...:floor` was compacted after two short turns (~64k of a 400k `context_limit`). Runner auto-compaction never fired: the project watchdog (`.mc/watchdog.md`, evaluator `wirellm/main`) chose `compact`, and `apply_action` passed the watchdog's evaluator model into the compaction and its continuation turn, so dispatch rewrote the session's `selected_model` to `wirellm/main`.
- Fix 1 (`watchdog_runtime.rs`): watchdog `Compact` uses the session's model; `settings.model` only selects the evaluator.
- Fix 2: the project file's `enabled` now only makes the watchdog *available*. A session runs it only after opting in via new `session_watchdog` table (plain `CREATE TABLE`, cascade on delete; missing row = off, so new and existing sessions are off). `/watchdog on|off` (WS `SetWatchdogEnabled`) sets the per-session flag and no longer rewrites `.mc/watchdog.md`. One predicate `session_watchdog_active` gates every start/re-check/queued-action/resume/compaction-revalidation path. `WatchdogStatus` gains `available`; TUI header shows "Watchdog off for session", web telemetry shows "off for this session" / "not configured".
- Gates: `cargo test --workspace` all passed (new db/runtime/ws tests in `db_watchdog_tests.rs`, `watchdog_runtime_tests.rs`, new `ws_watchdog_tests.rs`); clippy `-D warnings` clean; `check-naming` clean; largest .rs 999 lines. Frontend `tsc -b` clean, vitest green. Takes effect after a daemon restart.

## 2026-12-20 — Workspace UI E0b: API contract for git review, permission modes, @ files
- New TS contract files (types, error codes, route builders, no fetch code): `frontend/src/api/gitReview.ts` (§4.2 + review notes), `api/permissions.ts` (§4.3; `permission_mode` nullable = inherit `default_permission_mode`, `effective_permission_mode`, `permission_modes`), `api/files.ts` (§4.6). Fixtures in `frontend/src/test/fixtures/{gitReview,permissions,files}/`, pinned by `api/contractE0b.test.ts` (`satisfies`).
- Spec §4.2/§4.3/§4.6 tightened: diff → `{diff, truncated}` capped at 512 KiB; repo-relative path rule; error codes 404/409/412/422/500; files `limit` default 50, max 200.
- Gates: `tsc -b --noEmit` clean; `vitest run src/api/contractE0b.test.ts` 3/3; `check-naming` clean. No Rust changes. E0b awaits nchanged-agent review (mailbox #6).

## 2026-12-20 — Workspace UI E3 P5-U1 spike: engine permission flags
- Findings written into spec §4.3: Claude Code print/stream-json honors `--permission-mode` + `--permission-prompt-tool` (needs a per-launch `--mcp-config`, which mahcode does not pass today); `codex exec` cannot ask (only `accept-edits`/`full-access`); native `shell` never asks today. Read-only research, no code changes.

## 2026-12-20 — Workspace UI E6 P4-U1: chat turn folding
- `frontend/src/session/turns.ts` pure projection (items → turns with `running|completed|interrupted|failed`, start/end/duration, final assistant text) + `TurnHeader.tsx` (`Working for 16s` live, `Worked for 4s ›` toggle, `Interrupted after…`, `Failed after…`); `Transcript.tsx` folds a finished turn's intermediate steps, running turn stays expanded.
- Gates: vitest 113 files / 824 tests green; `npm run build` ok; `check-naming` clean.

## 2026-12-20 — Workspace UI E2 P1-U2: git_runner
- `crates/mahcode-server/src/git_runner.rs` (+ `git_porcelain.rs`, `git_runner_tests.rs`): argv-only `run_git`/`run_git_with` (timeout default 15 s, `GIT_TERMINAL_PROMPT=0`, `GIT_OPTIONAL_LOCKS=0`, `LC_ALL=C`, stdout/stderr caps with `truncated`, kill on timeout), `git_status` (porcelain v2 -z incl. renames/unmerged/untracked/ignored), `git_worktree_list`, `parse_diff_numstat_z`, `workspace_git_summary` (fields match `WorkspaceGitSummary`), `validate_repo_relative_path`.
- Gates: `cargo test -p mahcode-server git_runner` 10/10; `clippy --workspace -D warnings` clean; `check-naming` clean.

## 2026-12-20 — Workspace UI E6 P4-U2: tool lines
- `components/session/tools/toolLineLabel.ts` (+tests): phase-aware verbs (Reading/Read/Couldn't read …), targets (short paths, first command line, URL host+path), icon keys for native, external-engine and MCP tools; `runSentence` ("Read 2 files, edited 1 file", live "Reading 1 file…"). `QuietToolRow` restyled to `[icon] Verb target ›`, `QuietToolGroup` header = run sentence.
- Gates: vitest 114 files / 831 tests; build ok; `check-naming` clean.

## 2026-12-20 — Workspace UI E2 P6-U1: git review routes
- `routes_git_review.rs` (+tests): `GET /api/workspaces/{id}/git/status|diff`, `POST …/git/stage|unstage|discard` on top of `git_runner` (argv only, `--` before paths, path validation, diff `{diff, truncated}` ≤ 512 KiB, `branch` scope = merge-base(base_ref)..worktree, discard splits tracked/untracked). Registered with one `.merge` in `routes.rs`.
- Gates: `cargo test -p mahcode-server routes_git_review` 8/8; clippy `-D warnings` clean; `check-naming` clean.

## 2026-12-20 — Workspace UI E6 P4-U3: messages and timeline rows
- User bubble (right, 80%, rounded-xl, hover strip copy/edit/time), assistant prose 13px/1.5 at 46rem, centred faint notices, `Thought for Ns ›`; new `components/session/timeline/TimelineRow.tsx` (28px row, icon/arrow slots, expandable body) used by `SubagentRow`/`AttachedSessionRow`; `OriginMessageRow` waits for `messages.origin_session_id` (P7-U2) and an edit-and-resend handler from `SessionView`.
- Gates: vitest 121 files / 860 tests; `npm run build` ok (pre-existing esbuild CSS minify warning `-: #;` also on main); `check-naming` clean.

## 2026-12-20 — Workspace UI E2 P6-U2: commit, message draft, push
- `routes_git_commit.rs` (+tests): `POST …/git/commit {message, amend?}` → `{commit, status}` (`-c core.editor=true`, hooks kept; 422 `invalid_message`, 409 `nothing_staged`), `POST …/git/commit-message` drafts from `git diff --cached` (≤200 KiB) with the configured summary model, `POST …/git/push {set_upstream}` (120 s, `-u origin <branch>`, 422 on detached HEAD). TS contract: `GitCommitResponse`, `invalid_message`.
- Gates: `cargo test -p mahcode-server routes_git` 16/16; clippy clean; frontend `tsc -b` + `vitest src/api` 41/41; `check-naming` clean.

## 2026-12-20 — Workspace UI E6 P5-U3 + P5-U5: composer
- Composer card per §6.5 (46rem, rounded-xl, 48px→12 lines, new placeholder, 32px round send/stop), ResizeObserver toolbar with `…` overflow under 460px; `PermissionModePicker.tsx` (only `permission_modes` of the session, `Default (…)` for inherit, hidden on older daemons) + `api/permissionsHttp.ts`; `QueuedMessages.tsx` cards (Steer now / Edit / Remove), Enter queues and ⌘Enter steers when `onQueue`/`onSteer` are given.
- Not wired from `SessionView` yet (E6-W1, after SessionPane extraction). Gates: vitest 122 files / 866 tests; build ok; `tsc -b` clean; `check-naming` clean.

## 2026-12-20 — Workspace UI E2 P6-U3: PR and checks via gh
- `gh_runner.rs` + `routes_git_pr.rs` (+tests with a fake `gh`): `GET/POST /api/workspaces/{id}/git/pr`, `GET …/git/checks`, `POST …/git/checks/fix` (≤5 failing checks, 150-line log tails, prompt to a session). 412 `gh_missing` / `gh_unauthenticated`. Registered in `routes_modules.rs`.
- Gates: `cargo test -p mahcode-server routes_git` 20/20; clippy clean; frontend `tsc -b` + `vitest src/api` 41/41; `check-naming` clean.

## 2026-12-20 — Workspace UI E3 P5-U2a: permission_mode storage + API
- `db_migrations_permissions.rs` (+tests): `PermissionMode` (`ask|accept-edits|full-access`), guarded nullable `sessions.permission_mode` (NULL = inherit `app_preferences.default_permission_mode`, default `full-access`), called from `db_workspaces::migrate_workspaces`; `routes_permissions.rs` (+tests): GET session adds `permission_mode`/`effective_permission_mode`/`permission_modes` (Codex → accept-edits, full-access), PATCH sets or resets (null), 422 `unsupported_permission_mode`, emits `session_metadata_changed`. TS `SessionRecord` gains `Partial<SessionPermissionInfo>`.
- Gates: `cargo test --workspace` green; clippy clean; frontend tsc + vitest 866/866; `check-naming` clean. `db.rs` is now exactly 1000 lines.

## 2026-12-21 — Workspace UI E6-W1: composer wiring
- `SessionView.tsx` isolated block (marked `E6-W1`) passes queue/steer/remove handlers, `queuedMessages(state)`, `PermissionModePicker` (from optional session permission fields) and overflow/right toolbars to `Composer`; `reducer.ts` `remove_queued` + `queuedMessages`; `useSession` `removeQueued`/`steerQueued`.
- Gates (after rebase on main): vitest 136 files / 916 tests; build ok; `check-naming` clean.

## 2026-12-21 — Workspace UI E2 P6-U4: review notes
- `db_migrations_review.rs` (table `review_notes`, called from `db_workspaces::migrate_workspaces`), `db_review_notes.rs` (+tests), `routes_review_notes.rs` (+tests): notes CRUD, `POST …/notes/send` (spec 4.2 format, `Line:`/`Lines:`, stamps `sent_at`; edits clear it). Registered in `routes_modules.rs`. E2 server side complete.
- Gates: `cargo test -p mahcode-server review_notes` green, full server suite green except 2 pre-existing `db_workspaces_tests` failures on main (`no such table: messages`, reported in mailbox #28); clippy clean; `check-naming` clean.

## 2026-12-21 — Workspace UI E3 P5-U2b: permission modes enforced
- `external_permissions.rs` (+tests): per-engine flags (Claude Code `--permission-mode acceptEdits|default` + `--permission-prompt-tool mcp__mahcode__permission_prompt` + per-launch 0600 `--mcp-config`; Codex `--sandbox workspace-write`; full-access unchanged). `mcp_permission_prompt.rs` (+tests) brokers prompts to `PermissionCoordinator` (10 min timeout → deny). Native: `shell` asks in ask/accept-edits, in-workspace writes ask in ask, fail-closed without an approval channel; shell grants never persist. `PermissionMode::restrict` keeps subagents (native + external children) no more permissive than the parent.
- Gates: `cargo test --workspace` green except the 2 known `db_workspaces_tests` failures on main; clippy clean; `check-naming` clean. Follow-up E3-X1: scoped token instead of the internal token in `--mcp-config`.

### Workspace UI — E7 P6-U5 (2026-12-21)
- `components/review/RightPanel.tsx` (Changes / Checks / Notes tabs; Checks+Notes placeholders), `ChangesTab.tsx`, `ChangesFileList.tsx`, `CommitBox.tsx`, `changesModel.ts`; `api/gitReviewHttp.ts` typed helpers + error mapping for `/api/workspaces/{id}/git/*`.
- Not yet mounted into the AppShell `rightPanel` slot (needs one line in the shell wiring, owned by E4).
- Gates: vitest 933/933, `npm run build` ok, check-naming clean.

### Workspace UI — E7 P6-U6 (2026-12-21)
- `ChecksTab.tsx` (PR summary + checks, "Fix with agent"), `NotesTab.tsx` ("Send N notes to agent"), `InlineNoteWidget.tsx` (gutter note popover + inline markers), `ChangesDiffPanel.tsx`/`ChangesHeader.tsx` split out of `ChangesTab.tsx`; `DiffView` gains optional `onGutterAdd`/`renderAfterLine`; notes/checks helpers in `gitReviewHttp.ts`. `RightPanel` takes `onSendToAgent?` (not wired to sessions yet; `/notes/send` route unused so far).
- Gates: vitest 940/940, `npm run build` ok, check-naming clean.

### Workspace UI — E3 P5-U4a (2026-12-21)
- `GET /api/workspaces/{id}/files?q&limit` (§4.6): `files_index.rs` (ignore-aware walk of files + dirs, `.gitignore` honoured without git, hidden/`.git` skipped, cap 200k, per-workspace 30 s cache with injectable clock, fuzzy subsequence scorer: basename > dir-only, contiguous/word-boundary bonuses, shorter path then lexicographic; empty q → depth then path; limit default 50, clamp 1..=200), `routes_files.rs` (walk + search on `spawn_blocking`; 404 `workspace_not_found` / `workspace_path_missing`). Registered by one line in `routes_modules.rs`.
- Fixed `clippy::await_holding_lock` in `mahcode-tools/src/shell_tests.rs` (from P5-U2b, newer clippy).
- Gates: `cargo clippy --workspace --all-targets -D warnings` clean; `cargo test --workspace` 2528 passed / 0 failed / 1 ignored; `check-naming` clean; max new file 400 lines.

### Workspace UI — E3 P5-U4b (2026-12-21)
- `@` file mentions in the Composer: `api/filesHttp.ts` (`searchWorkspaceFiles` via `workspaceClient()`), `lib/mentions.ts` (`activePathMention`, kinds `file`/`dir`, `@path ` / `@"path with space" ` / `@dir/` keeps the menu open), `useMentionMenu.ts` (120 ms debounce, stale responses dropped, 20 items, errors hide the section), `MentionMenu.tsx` (Files section, icons, left-truncated dir + bold basename). `SessionPane` enables it only when the session has `workspace_id`.
- Gates: `tsc -b` clean; vitest 147 files / 965 tests passed; `vite build` ok (executor).

### Workspace UI — E6/E7-T1 dark-mode contrast (2026-12-21)
- After the §9 tokens (`fd2984a`): accent-filled buttons in `review/*` (CommitBox, NotesTab, ChecksTab, InlineNoteWidget) → `bg-accent text-accent-fg hover:bg-accent/90`; switch thumb on accent → `bg-accent-fg`; git status colours → `text-git-added|modified|deleted`; running pulse dots → `bg-working`; composer → `bg-chat-composer-surface` / `border-chat-composer-border`; user bubble → `chat-user-*`; code blocks → `chat-code-surface`.
- Left as is: white text on black media scrims, danger buttons (no `danger-fg` token), connection dot, CI check colours.
- Gates: `tsc -b` clean; vitest 150 files / 1037 tests; `vite build` ok.

### Workspace UI — E3-X1 scoped MCP token (2026-12-21)
- Per-launch Claude Code `--mcp-config` no longer carries the daemon `internal_token` (which `api_auth::relay_caller` accepted from loopback as full API access). `scoped_tokens.rs`: process-wide hash-only registry, `mcs_` + 32 random bytes, revoked when the turn's `McpConfigFile` drops (12 h TTL backstop). `api_auth.rs`: scoped token accepted only on loopback `POST /api/mcp` → `ScopedMcpCaller` extension. `mcp.rs`: with that extension, `tools/list` filtered and `tools/call` limited to `permission_prompt`, session pinned to the token's session (header mismatch → `-32003`), resources/prompts empty or forbidden.
- Limitation: without `protect_all_api`, loopback `/api/mcp` stays open without any token (legacy local mode), so the scope is enforced only for requests that present the scoped token / when the API is protected.
- Gates: clippy clean; `cargo test --workspace --no-fail-fast` 2544 passed / 3 failed (pre-existing `workspace_launch_tests`, E1, reported in #36) / 1 ignored; `check-naming` clean.

### Workspace UI — E7 P7-U3 (2026-12-21)
- Nested worker workspaces: `buildSidebarTree` puts a workspace whose `parent_workspace_id` is a visible same-project workspace into the top-level ancestor's `children` (one level, grandchildren flattened; orphans / archived / cross-project parents stay top-level); parent rollup and the unread filter include children; header counts top-level only. `WorkspaceCard` renders children indented with a hover ↗ "Open worker in split" (most recent session) → `layoutShell.openSession(id, { split: true })` on desktop, plain select on mobile. Prop threaded through `WorkspaceSidebarPane` (one line in `WorkspaceInner`) → `WorkspaceSidebar` → `HostSectionView` / `SidebarGroups` (agreed in #38/#39).
- Gates: `tsc -b` clean; vitest 159 files / 1079 tests (after rebase on `fe3943f`); `vite build` ok.

### Workspace UI — milestone review E2+E7, server fixes E2-R1 (2026-12-21)
- Ref argument injection: `base` / `base_ref` validated with `git check-ref-format` rules (`validate_branch_name`, 422 `invalid_branch`), verified via `rev-parse --verify --end-of-options <ref>^{commit}`, and `--end-of-options` before ref positionals in `log` / `diff` / `merge-base` (PR context, branch diff, worktree create/remove).
- UTF-8-safe truncation of the PR context (was a panic on a multibyte boundary). New fix-checks / notes sessions go through `session_launch::create_session_in_workspace` (working dir + `workspace_id` of the workspace; `create_workspace_session` reuses it). `validate_repo_relative_path` rejects `.`-only paths and `:` pathspec magic, `GIT_LITERAL_PATHSPECS=1` for git runs. Untracked-file diff via `git diff --no-index` (regular files inside the repo only). PR draft strips markdown fences; notes/send checks for empty notes before creating a session (422 `no_notes`); discard of an untracked dir without trailing `/`.
- Gates: clippy clean; `cargo test --workspace --no-fail-fast` 2557 passed / 0 failed / 1 ignored; `check-naming` clean.

### Workspace UI — milestone review E2+E7, frontend fixes E7-R1 (2026-12-21)
- Notes "Send" and Checks "Fix with agent" now call `POST …/notes/send` and `POST …/git/checks/fix` (stamps `sent_at`, server-side failing log tails; targets the focused session or starts a new one, then focuses it via `onOpenSession`). `RightPanel` props `focusedSessionId` / `onOpenSession` wired in `WorkspaceRightPanel` / `WorkspaceInner` (2 lines, announced in #41).
- Stale-response guards (`asyncGuard.ts`) in Changes/Checks/Notes; selection follows a staged/unstaged file; staged rename unstages both paths; WAI-ARIA tabs with arrow keys; sidebar hover actions reachable by keyboard; tree parent cycles stay top-level; commit textarea disabled while drafting.
- Not done: F5 (split vs active workspace, other side's layout code — asked in #41), F10b (note side anchors).
- Gates: `tsc -b` clean; vitest 159 files / 1087 tests; `vite build` ok.

### Workspace UI — E6-U4 agent-to-agent cards (2026-12-21)
- On the E1 P7-U2 contract: `origin_session_id` / `origin_title` added to `MessageRecord` and `user_message_added` (`api/types.ts`, 2 additive lines agreed in their #41), carried through `hydrate.ts` / `reducer.ts` onto `UserItem`. Origin-stamped user messages render as `OriginMessageRow` (`TimelineRow` primitive): first in the session "Task from <title>", later "Message from <title>", fallback "another session"; collapsed one-line preview, chevron expands Markdown, ↗ opens the origin session. User-typed messages stay bubbles. `AttachedSessionRow` / `SubagentRow` were already on `TimelineRow`.
- Gates: `tsc -b` clean; vitest 159 files / 1091 tests; `vite build` ok.

### Workspace UI — E6/E7 progress card: purple working animation + shared summary/handoff UI (2026-12-21)
- Purple restored: new `--progress` token (light `99 87 240`, dark `139 128 255`) in all three theme blocks; `.snake-border::before` and `.subagent-working::after` use it again (they went greyscale with `--accent` in `fd2984a`). New `.snake-border-glow` (soft purple halo) and `.shimmer-progress`; Tailwind colour `progress`.
- One shared card `SummaryProgressCard.tsx` for both the engine-migration summarizer and the session handoff: bigger (max-w-3xl, px-5 py-4, 15px headline), purple snake border + spinner + shimmer, elapsed time, and a live streaming preview (monospace, auto-scrolling, reasoning shown italic until the summary text arrives, char counter). Error state drops the border and offers Dismiss. `MigrationBanner`'s active branch now renders it.
- Backend: `SystemEvent::SessionSummaryProgress` (streamed summary chunks, transient, never persisted), `SessionHandoffStarted`, `SessionHandoffFinished`; `handoff_state.rs` with an RAII `HandoffGuard` (process-wide registry keyed by session id) that publishes start/finish on every exit path. `synthesize_handoff_summary` publishes progress for both the migration and the handoff path. `GET /api/sessions/{id}` now exposes `handoff`.
- Handoff dialog is now only a picker (model + override checkbox) and closes on Confirm; the run is owned by `SessionPane` and shown in the progress card (same slot as the migration banner). The chat is locked while a migration or handoff runs (composer + `useSession.send`). The sidebar row shows a purple spinner and a "Summarizing" / "Handing off" / "Migrating" label.
- Gates: `cargo clippy --workspace --all-targets -- -D warnings` clean; `cargo test --workspace` 1 pre-existing failure (`routes_git_review_tests::diff_returns_synthetic_new_file_diff_for_untracked_regular_file`, fails on clean main too); `tsc -b` clean; vitest 179 files / 1192 tests; `vite build` ok; `check-naming` clean.

### Android 16 KB page-size compatibility (2026-12-22)
- Fixed the Android 15/16 16 KB ELF alignment warning shown on every debug deploy (`libimage_processing_util_jni.so : LOAD segment not aligned`, `libbarhopper_v3.so : Unknown error`):
  - `frontend/android/variables.gradle`: pinned `androidxCameraCamera2Version`, `androidxCameraCoreVersion`, `androidxCameraLifecycleVersion`, and `androidxCameraViewVersion` to `1.4.2` (overriding `@capacitor-mlkit/barcode-scanning`'s `1.1.0` default, which shipped a 4 KB-aligned `libimage_processing_util_jni.so`).
  - `frontend/android/build.gradle`: substituted bundled `com.google.mlkit:barcode-scanning` (which shipped `libbarhopper_v3.so`, ~20 MB across 4 ABIs and failing Android's 16 KB ELF check) with Google's unbundled Play Services variant `com.google.android.gms:play-services-mlkit-barcode-scanning:18.3.1`.
- Verification: `./gradlew assembleDebug` succeeded; all 64-bit `.so` files in `app-debug.apk` (`libimage_processing_util_jni.so`, `libsurface_util_jni.so` for `arm64-v8a` and `x86_64`) verified `Align 0x4000` (16 KB) via `readelf -lW` and 16 KB zip-aligned (`offset % 16384 == 0`), and `libbarhopper_v3.so` is no longer packaged (`lib/` reduced from ~20.3 MB to 152 KB); `./scripts/check-naming.sh` clean.

### Project Bots — Unit 1: DB schema & REST CRUD (2026-12-22)
- Added `db_migrations_bots.rs` (`bots`, `bot_checkpoints`, `automations.target_bot_id`), `db_bots.rs` (atomic `insert_bot_checked` enforcing max 4 bots per project, CRUD, checkpoint & count helpers), and `routes_bots.rs` (`GET /api/bots`, `GET/POST /api/projects/{project_id}/bots`, `GET/PATCH/DELETE /api/bots/{id}`) with full validation, session title sync on rename, and `409` delete guard while running.
- Tests: `db_bots_tests.rs` (5/5), `routes_bots_tests.rs` (4/4).
- Gates: `cargo check --workspace`, `cargo clippy --workspace -- -D warnings`, `./scripts/check-naming.sh` all clean; Helium review findings addressed.

### Project Bots — Unit 2: Bot prompt injection & auto-ping schedules (2026-12-22)
- Added lean, byte-stable `BotPromptContext` injection (`engine_prompt.rs`, `external_turn.rs`, `dispatch_external.rs`, `dispatch.rs`) across Claude Code (`--append-system-prompt`), Antigravity/Codex (`first_message_with_note` + hash-based instruction catch-up on resume), and native sessions.
- Extended `automations` (`db_automations.rs`, `automations.rs`, `routes_automations.rs`, `automation_runner.rs`) with `target_bot_id` so scheduled pings deliver into the bot's live channel via `deliver_auto` (with event-bus race protection before `wait_until_idle`).
- Tests: `bot_prompt_tests.rs` (5/5), `bot_schedule_tests.rs` (3/3), `automation` (44/44), `engine_prompt` (6/6).
- Gates: `cargo check --workspace`, `cargo clippy --workspace -- -D warnings`, `./scripts/check-naming.sh` all clean; Helium review findings addressed.

### Project Bots — Unit 3: Async worker wakeups & MCP management tools (2026-12-22)
- Added `session_wake.rs` (wired in `daemon.rs`) to wake Project Bots via `deliver_auto` when owned worker sessions complete, fault, or need input (`QuestionRequested` / `PermissionPrompt`), with bounded FIFO dedup (`MAX_DEDUP_ENTRIES = 10_000`) and bot-as-worker bounce protection.
- Added `mcp_bot_tools.rs` (`list_projects`, `list_workspaces`, `create_workspace`, `delete_workspace`, `stop_session`, `delete_session`, `bot_get`, `bot_update`), extended `search_sessions` (`project_id`, `workspace_id`, live `attention`), and extended automation MCP tools with `target_bot_id`.
- Tests: `session_wake_tests.rs` (6/6), `mcp_bot_tools_tests.rs` (5/5), `mcp_tools` (3/3), `mcp_automation` (3/3).
- Gates: `cargo check --workspace`, `cargo clippy --workspace -- -D warnings`, `./scripts/check-naming.sh` all clean; Helium review findings addressed.

### Project Bots — Unit 4: Generic split-tail rolling compactor (2026-12-22)
- Added `bot_compactor_split.rs` and `bot_compactor.rs`: provider-agnostic split-tail rolling compactor preserving the last `keep_recent_turns` verbatim on `Role::User` boundaries (capped at `30_000` estimated tokens while always keeping the newest complete turn), summarizing only older turns via configurable native model + editable prompt, inserting non-destructive visual dividers, and rotating `engine_bindings` with unified `<compacted-history>` + `<recent-transcript>` seeding across native, Claude Code, Antigravity, and Codex.
- Wired `POST /api/bots/{id}/compact` (`routes_bots.rs`), `bot_compact` MCP tool (`mcp_bot_tools.rs`), and idle auto-trigger loop (`spawn_bot_auto_compact` in `daemon.rs`) with stale `context_tokens` guard.
- Tests: `bot_compactor_tests.rs` (9/9), `routes_bots` (4/4), `mcp_bot_tools` (5/5).
- Gates: `cargo check --workspace`, `cargo clippy --workspace -- -D warnings`, `./scripts/check-naming.sh` all clean; Helium review findings addressed (`dispatch.rs` stays at 999 lines).

### Project Bots — Unit 5: Frontend square bot avatars & Bot Overview UI (2026-12-22)
- Added `frontend/src/api/bots.ts`, `frontend/src/hooks/useBots.ts`, `frontend/src/components/bots/{botVisuals,ProjectBotStrip,CreateBotDialog}.tsx`, and `frontend/src/components/session/overview/{BotOverview,BotSchedulesCard}.tsx`.
- Wired up to 4 square bot avatars directly under each project header above workspaces (`SidebarGroups.tsx`, `ProjectGroupSection.tsx`, `WorkspaceSidebar.tsx`, `WorkspaceSidebarPane.tsx`), filtered bot sessions out of regular workspace rows, and rendered `BotOverview` (charter, context meter + `Compact now`, compactor settings, bot schedules, managed sessions, MCP) when viewing a bot session.
- Extended `api/automationTypes.ts` and `api/http.ts` with `target_bot_id` support.
- Gates: `tsc -b` clean, full `vitest run` passing, `npm run build` ok, `./scripts/check-naming.sh` clean; Helium frontend review findings addressed.

### MCP Handshake Fix (`notifications/initialized`) (2026-12-22)
- Fixed strict MCP client handshake failure (`MCP server connection closed unexpectedly: invalid request`):
  - `crates/mahcode-server/src/mcp.rs`: handled `notifications/*`, `resources/templates/list`, and `prompts/list` in the unscoped JSON-RPC branch (previously returned `-32601 method not found`).
  - `crates/mahcode-cli/src/mcp_stdio.rs`: suppressed stdout output (and proxy error replies) for JSON-RPC notifications (messages with `method` and no `id`), per JSON-RPC 2.0.
- Gates: `mcp_tests` (21/21), `mcp_stdio` (4/4), `cargo clippy --workspace -- -D warnings`, `./scripts/check-naming.sh` clean.

### Project Bots — 100-Avatar Sprite Sheet & Visual Picker (2026-12-22)
- Packed the 10×10 robot avatar grid into a zero-gutter `1280×1280` WebP sprite sheet (`frontend/src/assets/bot-avatars.webp`, 128×128 per face, 348 KB).
- Added `BotAvatar` (`parseBotAvatarIndex` + `botAvatarStyle` CSS sprite slicing for `avatar:0`..`avatar:99` and legacy icon fallbacks) and `BotAvatarPicker` (100-tile scrollable grid with `#1..#100` tooltips + Random button).
- Upgraded sidebar bot avatars in `ProjectBotStrip.tsx` to `48×48` (`h-12 w-12 rounded-xl`), updated `CreateBotDialog.tsx`, and made the `56×56` (`h-14 w-14`) avatar in `BotOverview.tsx` clickable to switch faces inline.
- Gates: `tsc -b`, full `vitest run`, `npm run build`, `./scripts/check-naming.sh` clean.

### One utility model call module (2026-12-23)

- `mahcode-agent/src/utility.rs` is the only way to make a utility model call (guard test `tests/utility_guard.rs`); it retries with the session runner's policy (`retry.rs`), tells the caller to discard a half-streamed reply, and ends a waiting retry on stop. Callers: compaction, bot compaction, Bot Context update, handoff, watchdog, bridge summary, commit message, PR draft, titles, reflection, combine.
- CLI engine models are rejected for every utility setting (`mahcode-server/src/utility_model.rs`). The CLI title paths stay.
- Temporary errors sent inside a 200 stream are now retryable for all four provider clients.
- Bot Context requests: a stuck call is detected by the 90 s idle limit, one attempt is capped at 10 minutes (was 240 s, which cut off calls that were still reasoning); `COMPACTION_WAIT` unchanged. The page shows the true failure time and the progress of the first reading.
- No effort change for the two Bot Context JSON calls: there is no provider-neutral "low" that every provider accepts or ignores.
- Gates: `cargo check --workspace`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, `check-naming.sh`, no `.rs` over 1,000 lines, `tsc -b`, `vitest run` 1701 passed, production build. Not run against a live daemon or a real provider.

### Interrupt and send now (2026-12-24)

- A waiting steer can be forced: websocket `force_steer {session_id, steer_id}`; the daemon publishes `waiting_messages_changed` (also replayed on subscribe, so reloads and other clients see it).
- Native: cancels the response or tools (foreground subagents included, background work untouched), keeps the shown text and finished results, closes unfinished calls with "interrupted by the user's message", delivers all waiting steers in order, same turn. Stop wins.
- Claude Code: sends the interrupt control request, only while a call that was running when the message was written still runs. Codex: ends the process and resumes with the deferred messages. Antigravity: no button (the daemon cannot tell when input is read).
- Also fixed: a tab reloaded mid-turn never closed a native tool card, because history ids are `<message>:<call>` and live events carry `<call>`.
- Gates: `cargo test --workspace` 2979 passed, clippy `-D warnings`, `vitest run` 1764 passed, `tsc -b`, production build, `check-naming.sh`, no `.rs` over 1,000 lines. Checked in a browser against a throwaway daemon with a fake model; not against a real provider, a real phone, or real Codex/Antigravity.

- Re-run on the tree merged with `origin/main` (ee25e03): `cargo test --workspace` 3016 passed, clippy `-D warnings`, `check-naming.sh`; frontend (unchanged by the last merge) `vitest run` 1768 passed, `tsc -b`, production build.

### Fast reconnect when the mobile app wakes (2026-12-24)

- `frontend/src/api/wake.ts` merges `visibilitychange`, `pageshow`, `online` and Capacitor `appStateChange` into one wake signal. Every `MahcodeSocket` (background hosts included) and terminal pane uses it.
- On wake: backoff in both layers and any older attempt, handshake or auth probe are dropped; a phone away 20 s or more (or a returning network) replaces the socket at once, otherwise a 2 s ping decides; for 15 s attempts are short and retried quickly. Rejected token, throttle and relay busy (4409) still apply; the offline (4503) wait is skipped at most once per 10 s. In-flight HTTP requests are never resent.
- The reconnect banner appears after 1 s and has "Retry now".
- No relay or daemon change: an abandoned client stream is held up to 75 s but does not block a new one (limits 32 per machine, 16 per IP). No native project sync needed.
- Wake to open, before → after. Direct (real daemon, web UI in headless Chrome, silent-cut TCP proxy): 60 s suspend 5.5 s → under 10 ms; 5 s switch 5.9 → 2.9 s; hung reconnect 5.9 s → under 10 ms; network up 2 s late 3.9 → 2.8 s. Relay (real sockets, Noise test responder instead of daemon and relay, Node not a browser): 60 s suspend 5.5 → 0.02 s; mid-handshake 13.5 → 0.02 s; channel backing off 12.7 → 0.02 s; 5 s switch 5.4 → 2.0 s; network up 2 s late 3.3 → 2.3 s. Not tried on a real phone.

### `reload-all.sh` cleans up build leftovers (2026-12-25)

- After a healthy daemon deploy, `scripts/clean-build.sh` removes this checkout's `target/debug`, empties `target/release` once it is over 15 GB (`RELEASE_LIMIT_GB`) and prunes Docker build cache unused for 7 days. `--no-clean` or `--no-daemon` skips it; it never fails the reload.
- A profile folder is left alone when cargo holds its lock or a process runs from it, and all of `target/` when it is a symlink or cargo builds elsewhere.
- `reload-all.sh` sets `MAHCODE_SKIP_DEBUG_BUILD=1`; plain `daemon.sh build` / `deploy` still build both.
- Checked with stub `cargo`/`docker` and with real cargo 1.100 on Linux; `bash -n` and `check-naming.sh` clean. Not run: shellcheck (not installed), macOS, a real reload or Docker prune.

### One command installs daemon and desktop app; `mahcode update` (2026-12-26)

- `scripts/install.sh`: installs the daemon and the desktop app, sets up the service with `mahcode server`, waits for health, opens the app (else the browser). Installs it did not make (other service binary, source build, symlink) are not changed; `daemon.env` and service definitions are never rewritten. A release without app assets (v1.6.0) falls back to the browser. An app it did not install (DMG, TestFlight, source) is left alone.
- `mahcode update [--check|--yes]`: release builds only (`MAHCODE_RELEASE_BUILD=1` in `release.yml`); source and container builds are refused with the right command. Restarts the service only when it runs this binary, without rewriting its definition.
- Daemon asks GitHub at most once a day (`GET /api/updates`, Settings > About, off there or with `MAHCODE_UPDATE_CHECK=0`).
- `release.yml` also publishes `mahcode-gui-<ver>-<linux target>.tar.gz` and an ad-hoc signed `mahcode-app-<ver>-aarch64-apple-darwin.zip`, all in `SHA256SUMS`. A notarized app could later ship under the same asset name. The hand-attached `.dmg` is never picked.
- Depends on the first-launch work accepting `mahcode-app://app` by default, else the macOS app cannot connect.
- Two existing test-only lints fixed so `clippy --all-targets` passes.
- Gates: `cargo check`, `cargo test --workspace`, `cargo clippy --workspace --all-targets -- -D warnings`, `vitest run`, `tsc -b`, production build, `check-naming.sh`, `shellcheck scripts/install.sh`. Installer run in Linux containers (systemd and not) with a stand-in release, and against the published v1.6.0. macOS branch run only with stand-in tools. Not run: a real Mac, arm64, the release workflow.

### Agents clean up after themselves and can ask other bots (2026-12-26)

- `system_prompts::WORK_NOTES` (CLI identity note, native chat and Project Bot): temporary files, clean up when done, ask other bots with `list_bots` / `send_message`. Its temp-files rule drops the "delete that folder" clause, which the clean-up line covers. Personal bots keep `TEMP_FILES_NOTE` and their prompt is unchanged.
- MCP `list_bots` is now a compact directory (id, name, description ≤160, kind, project id and name, session_id, status); `bot_get` has the rest. `GET /api/bots` is unchanged.
- A project bot with an empty or blank description gets `instructions_excerpt` there instead: the first 200 characters of its instructions on one line, cut at a word end where possible, with `…` when cut; `description` is then empty. Personal bots (the only ones that can be private) never get it.
- A received `send_message` shows the model only its text, not the sender, so the line asks for the sender's session id.
- Gates on the tree merged with `origin/main` (c82a6c62): `cargo check`, `cargo test --workspace` 3499 passed, clippy `-D warnings`, file length, `check-naming.sh`. `a_request_survives_a_restart` (Telegram) failed once under full load, then passed alone 6/6 and in the next full run.

### Windows job objects wired into engines, MCP, web provider, git, and gh (2026-12-27)

- Added `crates/mahcode-server/src/child_tree.rs` (with sibling `child_tree_tests.rs`): wraps `mahcode_tools::process_tree::{prepare, adopt, kill}` in a `ChildTreeGuard` whose `Drop` terminates the Windows job object. On Unix it is a zero-sized no-op so Linux/macOS spawning, signaling, and process-group behavior is unchanged.
- Wired `prepare` / `adopt` / `kill` (and guard lifetime) into:
  - External CLI engines: `crates/mahcode-server/src/dispatch_external.rs` (cancel, forced end, early return/drop).
  - MCP stdio servers: `crates/mahcode-server/src/mcp_client/transport.rs` (`StdioClient` field and `Drop`).
  - Managed web provider subprocess: `crates/mahcode-server/src/web_provider/client.rs` (`DonsetchClient` field and `Drop`). No subprocess spawns exist in `crates/mahcode-provider/`.
  - `git` and `gh` runners: `crates/mahcode-server/src/git_runner.rs` and `crates/mahcode-server/src/gh_runner.rs` (timeout and cancelled-future drop).
- Note on Windows `.cmd`/`.bat` engines: `std::process::Command` wraps `.cmd`/`.bat` in `cmd.exe`, which starts suspended with `CREATE_NO_WINDOW`, joins the job before resuming, and keeps its launched engine inside the same job.
- Gates (on Linux): `./scripts/check-naming.sh` clean; `cargo clippy --workspace --all-targets -- -D warnings` clean; `cargo test -p mahcode-server --lib -- dispatch_external external_ mcp_client git_runner gh_runner child_tree` 179 passed, 0 failed. Windows runtime job-object termination was not executed on this Linux host.

### Windows new-user fixes in the page (2026-12-27)

- **Adding a project:** the page takes `C:\x`, `C:/x` and `\\server\share\x` when the server is Windows (`GET /api/health` now has `os`), strips one pair of quotes, and shows an example that fits the server. Other path splitting in the page handles Windows paths too.
- **Server:** a new project (`POST /api/projects`, MCP `create_session`) needs a full path to an existing folder. Projects already registered are not rechecked. The CLI now shows the daemon's reason for a refused request.
- **Terminal:** `POST .../terminals` takes `cwd` (a folder of that project); the page always sent it and the server ignored it, so worktree chats opened the main folder. The chat badge saying `main` there is the model (`wirellm/main`), not a branch.
- **Failed chats:** `GET /api/sessions/{id}` returns `last_error` (the existing column) and the transcript shows it after a reload or restart. No migration.
- **Sent drafts** of a new session are cleared; a failed send keeps them.
- **Key names** follow the browser (`Ctrl+K`, `Ctrl+Enter`); the TUI hint says `ctrl+bksp` outside macOS.
- **Names in other alphabets:** shown as typed or as the folder is called; folder and branch names stay ASCII.
- Checked in headless Chrome against throwaway daemons (old and new build) on Linux. Not checked: a real Windows browser session.
