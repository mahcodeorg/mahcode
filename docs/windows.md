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

**In progress on the Linux side (don't start these here):**

- Model picker: show "Not signed in" for an AI tool that is installed but signed out.
- Second test round on the virtual machine, then the release.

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

**Idea for a later version, not decided:** a real Windows app (WebView2) with mahcode's own title bar
instead of the Edge window. `linux/` and `macos/` hold the existing apps.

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
| Start menu launcher and setup file | `windows/` |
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

Nothing yet. For each problem: steps, what you saw, what you expected, the mahcode version, and the
matching lines from `server.log`.
