# mahcode on Windows: state and next steps

For a chat (or person) that continues the Windows work on a Windows PC. State: 2026-12-27, `main` at
`ddc65eb0`. Rules for working in this repository are in [`AGENTS.md`](../AGENTS.md); user-facing
instructions and limits are in [`guides/installation.md`](guides/installation.md#windows); the full
history is in [`STATE.md`](STATE.md) (search for "Windows").

## Goal

mahcode runs natively on Windows 10/11 x64, without WSL: `mahcode serve`, the page in a browser
window, and Claude Code, Codex and Antigravity as AI tools. It ships in the next release (1.9.0).
Linux and macOS behaviour must not change because of Windows work.

## Where it stands

**Done, merged, and green in Windows CI:**

- Build, tests, paths (`C:\`, `\\server\share`), CRLF checkouts.
- Processes: every command, terminal and AI tool runs in a job object, so stopping it stops
  everything it started.
- Setup file with **mahcode** and **Stop mahcode** in the Start menu, plus `install.ps1`.
- First test on a Windows 11 virtual machine, and fixes for what it found: adding projects from the
  page, npm-installed Claude Code, finding newly installed tools without a restart, sign-in messages,
  deleting a worktree that is in use, terminals opening in the worktree.

- One-click **Connect** (install and sign in) for Claude Code, Codex and Antigravity, and a native
  WebView2 window with mahcode's own title bar (Edge or the default browser as the fallback).
- Setup, the uninstaller and **Stop mahcode** close that window (`mahcode-launcher.exe
  --close-window <folder>`) and wait for its process, which otherwise keeps the launcher's file open.

**Next:** a release.

**Not verified yet, and best done on a real PC:**

1. Install with the setup file as a normal user, then add a project from the page.
2. Real replies from Claude Code, Codex and Antigravity: a normal chat, file edits, Stop, a second
   message, a chat in a worktree.
3. Claude Code installed with npm as well as with Anthropic's installer.
4. Push and "Create PR" against a real GitHub repository.
5. High-DPI and several screens, sleep and wake, sign-out and restart of Windows.

**Known limits of this version:** locked personal bots are refused (never run unlocked); no
autostart, tray icon or `mahcode update`; the files are not signed, so SmartScreen warns; programs an
AI tool starts are closed when its turn ends; the Start menu entries always use port 4040.

Not tried on a real PC yet: the sign-in link and code box that Connect shows, its pasted-code entry
under Windows' pseudo console, and the launcher finding its own window by a mark.

## Good to know

- **Claude Desktop is not Claude Code.** mahcode uses the `claude` command-line tool, which has its
  own sign-in: `claude auth login`. If `claude` is not recognised:
  `& "$env:USERPROFILE\.local\bin\claude.exe" auth login` in PowerShell.
- Settings: `%APPDATA%\mahcode`. Chats and data: `%LOCALAPPDATA%\mahcode`, logs in its `logs`
  folder (`server.log`, `launcher.log`).

## Get a test build

Every run of the [windows-installer workflow](https://github.com/mahcodeorg/mahcode/actions/workflows/windows-installer.yml)
has a `windows-setup` artifact (GitHub sign-in needed). Pick the newest green run on `main`.

## Build it yourself

Needs Git, Node.js 22, [Rust](https://rustup.rs) (the version in `rust-toolchain.toml` is fetched by
itself), and Visual Studio Build Tools with "Desktop development with C++" (includes CMake). In
PowerShell:

```powershell
npm.cmd --prefix frontend ci
npm.cmd --prefix frontend run build
cargo build --release --bin mahcode
```

`scripts/package-windows.ps1` followed by `scripts/build-windows-setup.ps1` makes the same files as a
release.

**Try a build next to the installed mahcode,** with its own port, settings and data. Do not use port
4040: if this chat runs in mahcode, that is its own server, and stopping it ends the chat.

```powershell
$env:MAHCODE_DATA_DIR = "$PWD\.tmp\data"
$env:XDG_CONFIG_HOME = "$PWD\.tmp\config"
.\target\release\mahcode.exe serve --port 4141
```

## Where the code is

| What | Where |
|---|---|
| OS differences: folders, paths, finding programs | `crates/mahcode-core/src/platform.rs` |
| Job objects, stopping process trees | `crates/mahcode-tools/src/process_tree/` |
| Job objects for AI tools and helpers | `crates/mahcode-server/src/child_tree.rs` |
| Starting AI tools, npm `.cmd` files | `crates/mahcode-server/src/cli_command.rs` |
| Current `PATH` from the registry | `crates/mahcode-server/src/windows_path.rs` |
| Deleting worktrees | `crates/mahcode-server/src/workspace_remove.rs` |
| Windows paths in the page | `frontend/src/lib/paths.ts` |
| Connect (install and sign in) | `crates/mahcode-server/src/engine_connect.rs`, `engine_connect/` |
| Start menu launcher, its window and setup file | `windows/` |
| Build and test scripts | `scripts/*.ps1` |
| Windows CI | `.github/workflows/windows.yml`, `windows-installer.yml` |

## Working from the PC

1. `git pull`, then create a branch named `mahcode/windows-pc-<topic>`. Any `mahcode/windows-*`
   branch runs both Windows workflows when pushed.
2. Work on that branch, not on `main`: another machine works on this repository at the same time.
3. Put OS differences behind a small function with one version per system, not `cfg` blocks spread
   over the callers.
4. Before a merge: `cargo clippy --workspace -- -D warnings`, the tests of the crates you changed,
   the frontend checks if you touched it, and a green `windows` run. Linux checks run on the pull
   request or on the Linux machine.
5. Write down what you tried and what happened under "Findings" below, on your branch, and push it.
   That is how the other machine sees it. This repository is public: no names, account details, keys
   or private paths.

## Findings from the PC

Tested on a real Windows 11 x64 PC (2026-12-27, mahcode 1.8.0 built from `mahcode/windows-pc-easy-connect` based on `origin/mahcode/windows-signed-out-picker` `cb4d182f`):

### Verified working on Windows 11
- **Setup installer (`mahcode-1.8.0-x86_64-pc-windows-msvc-setup.exe`):** built cleanly with `scripts/package-windows.ps1` + `scripts/build-windows-setup.ps1` (static CRT check passed, zero MSVC/UCRT DLL imports), installed as a normal user into `%LOCALAPPDATA%\Programs\mahcode`, launched cleanly on `:4040`.
- **Antigravity CLI (`agy` 1.6.4):** installed via `irm https://antigravity.google/cli/install.ps1 | iex` into `%LOCALAPPDATA%\agy\bin\agy.exe` (and added to User `PATH`). Automatically reused existing Google OAuth sign-in (`agy login --status` exit 0), detected as Ready, Gemini chats and quota display worked immediately.
- **Claude Code CLI (`claude` 2.1.358):** installed via `irm https://claude.ai/install.ps1 | iex` into `%USERPROFILE%\.local\bin\claude.exe`. Note: Anthropic's Windows installer does **not** add `%USERPROFILE%\.local\bin` to User `PATH`, so mahcode's fallback search in `cli_command.rs` was essential. One-click Connect captured the 1-year `setup-token` into `%APPDATA%\mahcode\secrets\claude-oauth-token`, hot-reloaded `claude_auth`, ran real Opus 5.6 turns, and populated live quota (`5h` + `weekly`) via `rate_limit_event`.

### Issues found and fixed on branch `mahcode/windows-pc-easy-connect`
1. **Antigravity CLI install folder missing from fallback search (`cli_command.rs`):** `antigravity.google/cli/install.ps1` installs `agy.exe` into `%LOCALAPPDATA%\agy\bin`. Added `%LOCALAPPDATA%\agy\bin` and `%LOCALAPPDATA%\agy` to `engine_search_dirs("agy")` on Windows so discovery still works even if User `PATH` was not updated.
2. **One-click "Connect" for Claude Code, Antigravity, and Codex (`engine_connect.rs`, `routes_engine_status.rs`, `AiStep.tsx`, `OnboardingFlow.tsx`, `SignInPanel.tsx`):**
   - Users with Claude Desktop or Antigravity Desktop often expect mahcode to connect to the desktop app. Clarified in onboarding that mahcode uses the CLI tools, and added a primary **Connect** button in both Onboarding and the Model Picker (`POST` / `GET /api/models/engines/{id}/connect`).
   - Clicking **Connect** installs the missing CLI (`claude.ai/install.{ps1,sh}`, `antigravity.google/cli/install.{ps1,sh}`, or `npm install -g @openai/codex`), then runs interactive auth inside a wide `portable_pty` so browser OAuth opens directly without a popup console window and long tokens never wrap.
   - **Windows pitfall caught during live test:** PowerShell `Start-Transcript` does not capture stdout from native `.exe` console apps (`claude.exe`), which initially left Connect spinning after browser authorization. Switching to `portable_pty` fixed it completely on Windows (and unifies Windows/macOS/Linux).
   - **Claude 1-year token live reload (`claude_auth.rs`):** `claude setup-token` prints the 108-char `sk-ant-oat01-...` token instead of writing `~/.claude/.credentials.json`. Connect captures it from the PTY stream (with fallback to `claude auth login` for non-subscription accounts), saves it to `config_dir()/secrets/claude-oauth-token`, and updates `claude_auth` in memory (`RwLock` replacing `OnceCell`) so it takes effect immediately without restarting mahcode.
3. **Claude Code 2.1.358 bare model display names (`claude_code_discovery.rs`):** `claude 2.1.358` now returns bare `displayName` values (`"Opus"`, `"Sonnet"`, `"Fable"`, `"Haiku"`) in the `initialize` probe and puts the versioned name in `description` (`"Opus 5.6 · …"`). Updated `claude_code_models_from` / `default_name` to extract the versioned label from `description` when `displayName` omits digits (`Opus 5.6`, `Sonnet 5.6`, `Fable 5.2`, `Haiku 5.5`, `Default (Sonnet 5.6)`).

### Notes for the Linux/macOS side
- Branch `mahcode/windows-pc-easy-connect` is based on `origin/mahcode/windows-signed-out-picker` (`cb4d182f`).
- Verified on Windows 11. Linux was verified afterwards (see `docs/STATE.md`); macOS is not.

### Native Windows WebView2 app (`mahcode/windows-pc-webview2-app`)
- Replaced Edge `--app` launch with a native frameless **WebView2** window inside `windows/src/win/webview.rs` (`tao` + `wry`, 1.27 MB static-CRT binary, zero MSVC/UCRT DLL imports, automatic fallback to Edge/default browser if WebView2 Runtime is unavailable).
- Native Windows 11 DWM rounded corners (`DWMWCP_ROUND`), dark mode attribute, subtle border shadow (`DwmExtendFrameIntoClientArea`), single-instance focus, dark `#070709` pre-paint background + hidden-until-loaded reveal + branded splash loader in `frontend/index.html` (zero white flash), and `1540×920` default size.
- Integrated 34px custom title bar (`frontend/src/components/shell/WindowsTitleBar.tsx`) with drag region, double-click maximize/restore, and Windows 11 minimize/maximize/close controls; renders only when `window.__mahcodeWindow.platform === 'windows'` (no visual or behavioral change in browsers, macOS, or Linux).
