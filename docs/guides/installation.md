# Installation & Deployment Guide

This guide covers building, installing, and deploying `mahcode` (both the background daemon server and the terminal TUI).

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
