# Installation & Deployment Guide

This guide covers building, installing, and deploying `mahcode` (both the background daemon server and the terminal TUI).

---

## 1. Quick Turnkey Deployment

To build the release binary, install it to your user environment, set up your preferred TUI shortcut command, and start the daemon in one command:

```bash
# Clone the repository
git clone https://github.com/nchanged/mahcode.git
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

Use `./scripts/daemon.sh` for routine lifecycle control:

```bash
# Check running status and project list:
./scripts/daemon.sh status

# Start daemon in background:
./scripts/daemon.sh start

# Stop daemon:
./scripts/daemon.sh stop

# Restart daemon:
./scripts/daemon.sh restart

# Build and install without restarting the daemon:
./scripts/daemon.sh build [alias_name] [bin_dir]
```

### Ports & Customization

By default, the daemon binds to `http://127.0.0.1:4040`. You can customize the host and port via environment variables:

```bash
PORT=5050 HOST=127.0.0.1 ./scripts/daemon.sh start
```

To make such settings permanent, put them in the git-ignored `local.env` at the
repository root; see [Local configuration](local-config.md).

### Important File Paths

- **Binary**: `~/.cargo/bin/mahcode`
- **Data directory**: `~/.local/share/mahcode/`
  - SQLite database: `mahcode.db`
  - Daemon PID file: `mahcode-daemon.pid`
  - Daemon logs: `mahcode-daemon.log`
- **Configuration directory**: `~/.config/mahcode/`
  - Configuration file: `config.toml`
  - Custom agents: `~/.config/mahcode/agents/*.md`
  - Trusted MCP projects: `trusted-mcp-projects.json`
