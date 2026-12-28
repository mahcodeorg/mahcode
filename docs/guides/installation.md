# Installation & Deployment Guide

This guide covers installing `mahcode` from a release or from source, updating it and removing it.

---

## Install a release (macOS arm64, Linux x86_64/arm64)

On Windows see [Windows](#windows).

```bash
curl -fsSL https://raw.githubusercontent.com/mahcodeorg/mahcode/main/scripts/install.sh | sh
```

No Rust toolchain or `sudo` needed. The script:

1. downloads the daemon and the desktop app and checks them against the release's `SHA256SUMS`;
2. installs `~/.local/bin/mahcode`, and the app (`~/.local/bin/mahcode-gui` with a desktop entry on
   Linux; `/Applications/mahcode.app`, or `~/Applications` when that is not writable, on macOS);
3. sets up the background service (launchd / `systemd --user`) with `mahcode server`, waits until it
   answers, and opens the app (or the browser) on `http://127.0.0.1:4040`.

| Variable | Effect |
|---|---|
| `MAHCODE_NO_SERVICE=1` | only install the binary |
| `MAHCODE_NO_APP=1` | no desktop app; open the browser |
| `MAHCODE_NO_OPEN=1` | open nothing |
| `PORT=5050` | port of a new installation |
| `MAHCODE_VERSION=1.7.0` | a specific release |
| `MAHCODE_INSTALL_DIR=/dir` | where the binary goes |

What you may see instead:

- **No service** (container, WSL without systemd, root, no systemd user session): the binary is
  installed and the script prints the command that starts it (`mahcode serve`).
- **No desktop session** (SSH, headless): no app on Linux, nothing is opened, the address is printed.
  `loginctl enable-linger $USER` keeps the service running after you log out.
- **WebKitGTK 4.1 missing** (Linux): the browser is used and the package command for your
  distribution is printed. The app is not available before release 1.7.
- **Port in use**: nothing is started; the script says how to choose another port.
- **macOS app and a custom port:** the app finds a server on port 4040 by itself. For another port,
  add the printed address in the app as a server.

**Existing installations are not taken over.** If the service runs another binary (for example a
`./deploy.sh` install), or another `mahcode` is installed and this script's copy is not, nothing is
changed. An existing `daemon.env` and service definition are never rewritten. A desktop app the
script did not install (the DMG, TestFlight, a source build) is left as it is and only the daemon is
installed. Running the script again on its own installation replaces the files and leaves the service
running the old version until you restart it.

## Linux packages (.deb, .rpm, Arch)

Releases after 1.8.0 also carry packages with the daemon/CLI, the desktop app, its menu entry and a
systemd user unit. Download the file for your system from the
[latest release](https://github.com/mahcodeorg/mahcode/releases/latest) (a release lists only the
packages that passed their install tests):

| System | File | Install |
|---|---|---|
| Debian 12+, Ubuntu 22.04+ | `mahcode_<version>_amd64.deb` / `_arm64.deb` | `sudo apt install ./mahcode_*.deb` |
| Fedora | `mahcode-<version>-1.x86_64.rpm` / `.aarch64.rpm` | `sudo dnf install ./mahcode-*.rpm` |
| Arch, Omarchy (x86_64) | `mahcode-<version>-1-x86_64.pkg.tar.zst` | `sudo pacman -U ./mahcode-*.pkg.tar.zst` |

The daemon needs glibc 2.34 and the libstdc++ of GCC 11 or later. Debian 11 and Ubuntu 20.04 are too old.

**The desktop app's libraries.** On Debian, Ubuntu and Fedora, WebKitGTK 4.1 is a *recommended*
dependency: `apt` and `dnf` install it by default. On a server leave it out with
`sudo apt install --no-install-recommends ./mahcode_*.deb` (which also skips `git`; install it
yourself) or `sudo dnf install --setopt=install_weak_deps=False ./mahcode-*.rpm`. `pacman` installs
no optional dependencies by itself, so the Arch package requires WebKitGTK; for an Arch server
without it, use `install.sh`.

**Starting it.** Installing starts nothing: mahcode runs per user. Opening **Mahcode** from the
application menu starts your daemon and enables it for your next logins. Without the app:

```bash
mahcode server start        # enables and starts the packaged user unit
loginctl enable-linger $USER   # servers: keep it running after you log out
```

The unit is `/usr/lib/systemd/user/mahcode.service`. `mahcode server status|restart|stop|logs` work
on it; `mahcode server uninstall` disables it. Set `PORT`, `HOST` and so on in
`~/.config/mahcode/daemon.env`. `server install --binary` does not apply.

**Updating.** Download the new package and install it the same way, then `mahcode server restart`.
`mahcode update` refuses, because the package manager owns the files.

**If `install.sh` or a source install is already there**, installing the package changes nothing in
your home directory and there is still only one daemon:

- `~/.config/systemd/user/mahcode.service` takes precedence over the packaged unit, so the old
  binary keeps serving, and the menu entry only starts that service.
- `~/.local/share/applications/Mahcode.desktop` hides the package's menu entry, and `~/.local/bin`
  or `~/.cargo/bin` usually comes before `/usr/bin` in `PATH`.

To switch to the package, remove the old install (not your data) and start again:

```bash
~/.local/bin/mahcode server uninstall      # or ~/.cargo/bin/mahcode
rm -f ~/.local/bin/mahcode ~/.local/bin/mahcode-gui \
      ~/.local/share/applications/Mahcode.desktop ~/.local/share/mahcode/app-install
/usr/bin/mahcode server start
```

(Source installs: also remove `~/.cargo/bin/mahcode`, `mahcode-gui` and your shortcut.)

**Removing.** First `mahcode server uninstall`, then `sudo apt remove mahcode`,
`sudo dnf remove mahcode` or `sudo pacman -R mahcode`. Your data in `~/.local/share/mahcode` and
`~/.config/mahcode` is never deleted. A daemon that is still running stays until you log out.

**AUR.** `./scripts/package-linux.sh aur --input DIR --out DIR` (`DIR` with the release's
`SHA256SUMS`) writes the `mahcode-bin` recipe. It is not published yet.

## Windows

For 64-bit x86 Windows 10 or 11. No administrator rights and no terminal needed.

### Setup file (recommended)

1. From the [latest release](https://github.com/mahcodeorg/mahcode/releases) download
   `mahcode-<version>-x86_64-pc-windows-msvc-setup.exe`.
2. Double-click it and click through. You can ask for a desktop icon; **Start mahcode** is offered
   at the end.

**SmartScreen:** the file is not signed, so Windows shows "Windows protected your PC" with
"Unknown publisher". Choose **More info → Run anyway**. The browser may also ask you to keep a file
that "isn't commonly downloaded". To check the file first, compare
`Get-FileHash <file>` with its line in the release's `SHA256SUMS`.

The Start menu then has:

- **mahcode** — starts the server in the background when it is not running and opens mahcode in a
  window of its own, with mahcode's title bar (Microsoft's WebView2, part of Windows 11 and of
  up-to-date Windows 10). Without WebView2 it opens an Edge window instead, and without Edge your
  default browser. Starting it again brings the open window to the front. The server keeps running
  when you close the window.
- **Stop mahcode** — shuts the server down, as Ctrl+C would, and closes mahcode's window. This
  interrupts running chats.

The server listens on `http://127.0.0.1:4040`. If it cannot start, a message says why. Logs are in
`%LOCALAPPDATA%\mahcode\logs` (`server.log`, `launcher.log`; each is limited to 5 MB plus one
older file).

**Stop mahcode** also stops a server that the terminal interface (`mahcode` in a terminal) started.
Port 4040 is fixed for the Start menu entries: a port set in `config.toml` is not used by them.

**Upgrade:** run the newer setup file. If mahcode is running it asks before stopping it; in a silent
install (`/VERYSILENT`) it changes nothing and ends with an error code. An open mahcode window is
closed, also by a silent install when the server is not running; if it does not close, nothing is
changed. The uninstaller does the same. Close terminals that run
`mahcode` first. A setup file older than the installed mahcode asks before replacing it; a silent
install refuses unless you add `/ALLOWDOWNGRADE`. Upgrading this way also
works over an installation made by the script below, and the other way round.

**Uninstall:** **Settings → Apps → Installed apps → mahcode**. This removes the program, the
shortcuts and the `PATH` entry. Your chats, settings and keys stay in `%LOCALAPPDATA%\mahcode` and
`%APPDATA%\mahcode`, and your project folders are not touched; delete those two folders only if you
want the data gone for good.

### PowerShell script

```powershell
irm https://raw.githubusercontent.com/mahcodeorg/mahcode/main/scripts/install.ps1 | iex
mahcode serve
```

Then open `http://127.0.0.1:4040`. This installs `mahcode.exe` alone, without Start menu entries:
keep the window with `mahcode serve` open; Ctrl+C stops it.

The script downloads `mahcode-<version>-x86_64-pc-windows-msvc.zip`, checks it against the
release's `SHA256SUMS`, puts `mahcode.exe` into `%LOCALAPPDATA%\Programs\mahcode` and adds that
folder to your user `PATH`. Set these before running it if you need them:

```powershell
$env:MAHCODE_VERSION = '1.9.0'          # a specific release
$env:MAHCODE_INSTALL_DIR = 'D:\mahcode'  # another folder
```

The script takes the newest stable release that has a Windows download. Releases made before
Windows support have none; the script says when it installs an older one for that reason. It does not replace a newer installed mahcode
with an older one unless you name the version in `MAHCODE_VERSION`.

**Upgrade:** stop mahcode and run the script again. While the installed `mahcode.exe` is running
it changes nothing and says how to stop it. `mahcode update` does not work on Windows yet.

**Unsigned program:** `mahcode.exe` has no code signature. If you download the zip with a browser
and start the program from Explorer, Windows SmartScreen shows "Windows protected your PC /
Unknown publisher"; choose **More info → Run anyway**. Check the file first:
`Get-FileHash <zip>` must match the line in `SHA256SUMS`. Antivirus software may also inspect or
block it.

**Not there yet on Windows:**

- personal bots with the folder lock ("locked" bots): their turns are refused;
- saving a received file into a bot's folder;
- autostart and `mahcode server` (the background service): start mahcode yourself after signing in;
- a tray icon;
- `mahcode update`;
- background commands stop when mahcode stops or restarts (on Linux and macOS they keep running);
- programs that an AI tool (Claude Code, Codex, Antigravity) starts during a turn, such as a dev
  server or an editor, are closed when that turn ends. Links opened in a browser that is already
  running stay open. Start long-running programs yourself, for example in mahcode's terminal.

The agent's shell commands run in Git Bash when Git for Windows is installed, else in PowerShell.

**Uninstall (script):** stop mahcode, delete `%LOCALAPPDATA%\Programs\mahcode` (or your folder), and
remove that entry under **Edit environment variables for your account → Path**. Your chats, settings
and keys stay in `%LOCALAPPDATA%\mahcode` and `%APPDATA%\mahcode`; delete those two only if you want
them gone for good.

## Connect an AI tool

mahcode can run chats with Claude Code, Codex and Antigravity through their command-line tools (not
their desktop apps). Where one is missing or signed out (first-run setup and the model picker),
**Connect** installs it on the computer running mahcode and starts its sign-in.

- **Needed for the install:** `bash` and `curl` on Linux and macOS; Node.js (`npm`) for Codex. If
  npm may not write to its global folder, run `npm config set prefix ~/.local` once.
- **Sign-in link:** when the tool prints one, Connect shows it, so you can open it yourself, also
  from a phone. Claude Code and Antigravity then show a code on that page to paste back into
  mahcode.
- **A computer without a display** (a server, or mahcode run as a service without a desktop): use
  the link on any device. Codex signs in with a one-time code there, which your ChatGPT settings
  must allow. A link marked "only works on the computer running mahcode" returns to that computer.
- **Claude Code** gets a one-year token, saved in `~/.config/mahcode/secrets/claude-oauth-token`
  (`%APPDATA%\mahcode\secrets` on Windows), readable by you only on Linux and macOS. A
  `CLAUDE_CODE_OAUTH_TOKEN` in mahcode's environment or your shell profile wins over that file
  after a restart.

If Connect fails, run the command it shows in a terminal on that computer, then **Check again**.

## Update

```bash
mahcode update            # asks first: restarting the service interrupts running chats
mahcode update --yes      # no question
mahcode update --check    # only report
```

`update` replaces the daemon and the app the installer added together, and restarts the service only
when it runs that binary. It refuses for source builds (`git pull && ./deploy.sh`) and container
images (`docker pull ghcr.io/mahcodeorg/mahcode:latest`). An app installed from the DMG or TestFlight
is updated the way you installed it. Releases before 1.7 have no `update`: run the installer again.

The daemon asks GitHub once a day whether a newer release exists, sending only that request, and
**Settings → About** shows it with the command to run. Turn it off there, or with
`MAHCODE_UPDATE_CHECK=0` in the daemon's environment.

---

## 1. Quick Turnkey Deployment

To build the release binary, install it to your user environment, set up your preferred TUI shortcut command, and start the daemon in one command:

```bash
# Clone the repository
git clone https://github.com/mahcodeorg/mahcode.git
cd mahcode

# Run automated deployment
./deploy.sh
```

By default, `./deploy.sh` (which links to `./scripts/deploy.sh`):
1. Compiles the optimized release binary and debug binary.
2. Installs the executable into `$HOME/.cargo/bin/mahcode`.
3. Creates a shortcut alias in your user bin directory (`~/.local/bin` or `~/.bin`).
4. Starts or restarts the background daemon server on `http://127.0.0.1:4040`.
5. Verifies daemon health.

---

## 2. Customizing the CLI / TUI Shortcut Alias

Not everyone wants the same command name to launch the TUI or CLI. Some users prefer `mc`, some prefer `mac`, `mahc`, or simply the full binary name `mahcode`.

You can pass the desired shortcut name directly as the first argument:

```bash
# Use 'mc' as your shortcut (e.g. ~/.local/bin/mc -> ~/.cargo/bin/mahcode)
./deploy.sh mc

# Use 'mac' as your shortcut (recommended to avoid conflict with MinIO Client 'mc')
./deploy.sh mac

# Use 'mahc'
./deploy.sh mahc

# Do not create an alias (use standard ~/.cargo/bin/mahcode directly)
./deploy.sh none
```

### Specifying a Custom Bin Directory

If your shell uses a specific directory in your `$PATH` (such as `~/.local/bin`, `~/.bin`, or `/usr/local/bin`), pass it as the second argument:

```bash
# Syntax: ./deploy.sh [alias_name] [target_bin_dir]
./deploy.sh mc ~/.local/bin
./deploy.sh mac ~/.bin
```

Or configure via environment variables:

```bash
ALIAS_NAME=mc BIN_DIR=~/.local/bin ./deploy.sh
```

### Ensuring Your Bin Directory Is in `$PATH`

Check that your installation directory is in your shell's `$PATH`:

```bash
echo "$PATH"
```

If neither `~/.local/bin` nor `~/.bin` is present, add it to your shell configuration (`~/.zshrc` or `~/.bashrc`):

```bash
export PATH="$HOME/.local/bin:$HOME/.cargo/bin:$PATH"
```

---

## 3. Launching the TUI

Once deployed, the shortcut command is available anywhere in your terminal:

```bash
# Launch the interactive terminal UI directly:
mc
# or
mac
# or
mahcode tui

# Resume a specific session:
mc tui --session <session-id>
# or
mahcode tui --session <session-id>
```

> **Note:** Running `mahcode` (or your shortcut) without subcommands automatically defaults to opening the full interactive TUI. If the daemon process is not running, the binary will automatically spawn it in the background on startup.

---

## 4. Managing the Daemon

The background daemon handles project state, SQLite message persistence, tool executions, and inbound MCP connections.
It runs as an OS service managed by `mahcode server` (`mc server` is the same command):

| Platform | Service | Definition |
|---|---|---|
| macOS | launchd LaunchAgent `gui/$UID/dev.mahcode.daemon` | `~/Library/LaunchAgents/dev.mahcode.daemon.plist` |
| Linux | systemd user unit `mahcode.service` | `~/.config/systemd/user/mahcode.service` |

```bash
mahcode server start      # installs the service when missing, starts it, waits up to 15 s for /api/health
mahcode server status     # running/stopped/not installed, pid, uptime, binary, health, log path
mahcode server restart
mahcode server stop       # stays stopped (no crash restart) until `start` or the next login
mahcode server logs [-f] [-n N]
mahcode server install [--binary PATH]   # re-render after binary path or env changes
mahcode server uninstall

# The script delegates to the installed binary:
./scripts/daemon.sh start|stop|restart|status|logs
./scripts/daemon.sh build [alias_name] [bin_dir]    # build + install, service keeps the old binary
./scripts/daemon.sh deploy [alias_name] [bin_dir]   # build + install + `server install` + `server restart`
```

Behaviour:

- **Crash recovery:** launchd `KeepAlive {SuccessfulExit: false}` / systemd
  `Restart=on-failure` restart a crashed daemon (at most every 5 s). A clean stop is not
  restarted.
- **Binary:** the service runs `~/.cargo/bin/mahcode` (never a `target/` build directory
  unless you pass `--binary`). Rebuilding replaces that file, but the running daemon keeps
  the old one until `mahcode server restart` / `./scripts/daemon.sh deploy`.
- **macOS app bundle:** on macOS the service runs a signed copy of that binary inside
  `~/Library/Application Support/mahcode/mahcode Agent.app` (bundle id `dev.mahcode.agent`),
  refreshed by `server install` / `restart` and `./scripts/daemon.sh build|deploy` only when
  the binary changed. Privacy prompts caused by tools and MCP servers (Accessibility,
  Automation) name **mahcode Agent**: grant that entry once in **System Settings → Privacy &
  Security** (not the **mahcode** Mac app). With `MAHCODE_CODESIGN_IDENTITY` configured
  (`scripts/macos-signing-setup.sh`) grants persist across updates; ad-hoc signed bundles are
  asked again after each update. A leftover **mahcode** entry from older builds (the bare CLI
  binary) can be removed. See [Local configuration](local-config.md#macos-privacy-prompts-under-launchd).
- **`mc` auto-start:** when the service is installed for the configured port, `mc` starts it
  through launchd/systemd instead of spawning a child daemon.
- **Linux:** needs a systemd user session. Containers (for example the Kubernetes pod,
  where the daemon is PID 1) print a clear error; run `mahcode serve` directly there. To
  keep the user service running after logout, run `loginctl enable-linger $USER`.

### Ports & Customization

By default, the daemon binds to `http://127.0.0.1:4040`. Settings live in
`~/.config/mahcode/daemon.env` (`PORT`, `HOST`, `MAHCODE_ALLOWED_ORIGINS`, ...).
`mahcode server install` fills it from the environment, then the existing file, then the
checkout's `local.env`:

```bash
PORT=5050 mahcode server install && mahcode server restart
```

See [Local configuration](local-config.md).

### Important File Paths

- **Binary**: `~/.cargo/bin/mahcode` (macOS service copy: `~/Library/Application Support/mahcode/mahcode Agent.app`)
- **Data directory**: `~/.local/share/mahcode/`
  - SQLite database: `mahcode.db`
  - Service log (macOS): `logs/daemon.log` (rotated to `daemon.log.1` above 10 MB on start)
- **Configuration directory**: `~/.config/mahcode/`
  - Configuration file: `config.toml`
  - Service environment: `daemon.env`
  - Custom agents: `~/.config/mahcode/agents/*.md`
  - Trusted MCP projects: `trusted-mcp-projects.json`

## 5. Optional Modules

Optional modules are compiled in with cargo features listed in `MAHCODE_FEATURES`
(`local.env`, comma-separated) and are inert until installed:

| Module | Feature | Install | Guide |
|---|---|---|---|
| Browser control (drive your real Chrome/Chromium) | `browser` | `mahcode browser install` + load the unpacked extension | [browser.md](browser.md#install) |

---

## Uninstall

On Windows see [Windows](#windows). On Linux and macOS, first the service and the binary:

```bash
mahcode server uninstall          # stops the service and removes its definition
rm ~/.local/bin/mahcode           # source installs: ~/.cargo/bin/mahcode and your shortcut
```

The desktop app on Linux:

```bash
rm -f ~/.local/bin/mahcode-gui \
      ~/.local/share/applications/Mahcode.desktop \
      ~/.local/share/icons/hicolor/256x256/apps/mahcode.png \
      ~/.local/share/mahcode/app-install
```

The desktop app and the service's app bundle on macOS (quit the app first):

```bash
rm -rf /Applications/mahcode.app ~/Applications/mahcode.app \
       "$HOME/Library/Application Support/mahcode"
rm -f ~/.local/share/mahcode/app-install
```

**Optional, and permanent:** your chats, projects, bots, settings and keys.

```bash
rm -rf ~/.local/share/mahcode ~/.config/mahcode
# Linux app and web-tool caches
rm -rf ~/.local/share/mahcode-gui ~/.cache/mahcode-gui ~/.cache/donsetch
# macOS app storage
rm -rf ~/Library/WebKit/dev.mahcode.app ~/Library/Caches/dev.mahcode.app
rm -f ~/Library/Preferences/dev.mahcode.app.plist
```

On macOS, tokens the app saved are in Keychain Access under `dev.mahcode.app`. If you set
`MAHCODE_DATA_DIR`, the data is there instead of `~/.local/share/mahcode`. `~/.cache/donsetch`
is also used by DonSeTch if you installed it yourself.
