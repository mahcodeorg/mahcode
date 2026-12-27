# Runbook: Install mahcode CLI & Daemon

Use this runbook when the user asks you to install `mahcode` on macOS or Linux,
or run it via Docker.

Follow the rules in [`README.md`](README.md) (confirm OS/arch, ask before
installing system packages, never print tokens).

On 64-bit Windows, a person installs with the setup file from the latest release
([installation guide](../guides/installation.md#windows)). As an agent in a terminal use the
PowerShell script from the same section: it installs `mahcode.exe` only (no Start menu entry, no
service, no autostart), so tell the user to run `mahcode serve`, and read them the list of what does
not work there yet.

---

## Option A: Install Prebuilt Release (Recommended, macOS / Linux)

```bash
curl -fsSL https://raw.githubusercontent.com/mahcodeorg/mahcode/main/scripts/install.sh | sh
```

No Rust toolchain or `sudo`. It installs `~/.local/bin/mahcode` and the desktop app, sets up and
starts the background service, waits until it is healthy and opens the app (or browser).

- On a headless or remote machine nothing is opened; tell the user the printed address.
- `MAHCODE_NO_SERVICE=1` installs only the binary, `MAHCODE_NO_APP=1` skips the app,
  `MAHCODE_NO_OPEN=1` opens nothing. Other options: [installation guide](../guides/installation.md).
- If it says **"already set up ... Nothing was changed"** (for example a `./deploy.sh` install), stop
  and report that. Do not work around it without asking the user.
- If it prints **"Start it by hand"**, there is no usable service manager: run that command under the
  user's process supervisor.
- If it says WebKitGTK is missing, ask before running the printed `sudo` command, then re-run.

Verify (use `~/.local/bin/mahcode` if it is not on `PATH`; do not edit shell files without asking):

```bash
mahcode --version
mahcode server status
curl -fsS http://127.0.0.1:4040/api/health
```

Update later with `mahcode update` (it restarts the service, which interrupts running chats: ask the
user first). Releases before 1.7 have no `update`; re-run the installer.

---

## Option B: Build & Install from Source (macOS / Linux)

### 1. Check Prerequisites

```bash
uname -s && uname -m
command -v git cargo rustc cmake c++ node npm
rustc --version 2>/dev/null
node --version 2>/dev/null
```

Requirements:
- **OS**: macOS or Linux (Windows is untested).
- **Rust**: `1.85+` (2024 edition).
- **Git**: required to clone the repo.
- **CMake and a C++ compiler**: build the speech recognition engine
  (Debian/Ubuntu `cmake g++`, Arch `cmake base-devel`, macOS
  `xcode-select --install` and `brew install cmake`).
- **Node.js 20+ & `npm`** (optional): builds the embedded Web UI (`frontend/dist`).
  Without `npm`, the daemon still compiles and runs, but the web root shows build
  instructions instead of the UI.

### 2. Ask the User Before Proceeding

Before installing missing tools or building, ask the user:
1. If `cargo`/`rustc` is missing or older than 1.85: *"Rust 1.85+ is required. May I install it via `rustup` (`https://sh.rustup.rs`)?"*
2. If `cmake` or a C++ compiler is missing: ask before installing them.
3. Which CLI shortcut name they want (default `mahcode`; common short aliases are
   `mc` or `mac` — note `mc` may conflict with Midnight Commander).
4. Where to clone the repository if not already inside a `mahcode` checkout.

### 3. Install Missing Prerequisites (only if approved)

```bash
# Rust toolchain (if missing)
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y
source "$HOME/.cargo/env"
```

### 4. Clone and Deploy

If not already in a `mahcode` checkout:

```bash
git clone https://github.com/mahcodeorg/mahcode.git
cd mahcode
```

Run `./deploy.sh` (symlink to `./scripts/deploy.sh`, which runs `./scripts/daemon.sh deploy`):

```bash
# Default binary name 'mahcode' (no extra alias)
./deploy.sh

# Or with a custom shortcut alias (e.g. 'mc' or 'mac'):
./deploy.sh mc
# Or with custom alias + bin directory:
./deploy.sh mc ~/.local/bin
```

`./deploy.sh` builds `frontend/dist` (if `npm` is present), compiles release and
debug binaries, installs `~/.cargo/bin/mahcode`, creates the optional alias in
`~/.local/bin` or `~/.bin`, installs the OS service (launchd `dev.mahcode.daemon`
on macOS, systemd user unit `mahcode.service` on Linux), and starts it.

### 5. Verify

```bash
command -v mahcode   # or your chosen alias, e.g. command -v mc
mahcode --version
mahcode server status
curl -fsS http://127.0.0.1:4040/api/health
```

Expected: `mahcode server status` reports running/healthy on `127.0.0.1:4040`,
and `/api/health` succeeds.

Configure your providers or gateways in `~/.config/mahcode/config.toml` (or use installed CLI engines like Claude Code, Codex, or Antigravity).

---

## Option C: Run the Prebuilt Container Image (Docker)

Use this when the user wants to run the daemon in a container without compiling
Rust. Prebuilt multi-arch images (`linux/amd64`, `linux/arm64`) are published to
`ghcr.io/mahcodeorg/mahcode:latest`.

### 1. Check Prerequisites

```bash
command -v docker openssl
docker info >/dev/null 2>&1 && echo "docker ok"
```

### 2. Generate an API Token File (`0600`)

The container binds `0.0.0.0:4040`. Non-loopback binds refuse to start without
`MAHCODE_API_TOKEN` or `MAHCODE_API_TOKEN_FILE`.

```bash
umask 077
mkdir -p ~/.config/mahcode
openssl rand -base64 48 | tr -d '/+=\n' > ~/.config/mahcode/api-token
```

**Never** `cat` or print `~/.config/mahcode/api-token`.

### 3. Start the Container

```bash
docker run -d --name mahcode --restart unless-stopped \
  -p 127.0.0.1:4040:4040 \
  -v mahcode-data:/data \
  -e MAHCODE_API_TOKEN_FILE=/run/secrets/token \
  -v "$HOME/.config/mahcode/api-token:/run/secrets/token:ro" \
  ghcr.io/mahcodeorg/mahcode:latest
```

### 4. Verify

```bash
docker ps --filter name=mahcode
curl -fsS http://127.0.0.1:4040/api/health
```

Note: `/api/health` is unauthenticated; `/api/v1/*` routes require
`Authorization: Bearer <token>`.

---

## Common Failures & Fixes

| Symptom | Cause & Fix |
|---|---|
| `mahcode: command not found` after `./deploy.sh` | `~/.cargo/bin` or `~/.local/bin` is not in `$PATH`. Tell the user to add `export PATH="$HOME/.local/bin:$HOME/.cargo/bin:$PATH"` to `~/.zshrc` or `~/.bashrc` and open a new shell. |
| `mahcode server start` fails in a Linux container | `mahcode server` requires a systemd user session. Inside containers, run `mahcode serve --host 0.0.0.0 --port 4040` directly instead. |
| Docker container exits immediately with token error | `MAHCODE_API_TOKEN_FILE` is missing or unreadable, or the bind is non-loopback without a token. Verify the mount path `/run/secrets/token` and file permissions. |
| `npm` missing during `./deploy.sh` | Binary still builds, but the Web UI is omitted. Install Node.js 20+ (with user approval) and re-run `./scripts/daemon.sh deploy`. |
| Linux daemon stops on logout | Run `loginctl enable-linger "$USER"` (ask user first). |

---

## Never Do

- Never print `~/.config/mahcode/api-token` or pass `MAHCODE_API_TOKEN=<literal>`
  in a command if `MAHCODE_API_TOKEN_FILE` can be used.
- Never install `rustup`, Homebrew, or Docker packages without asking the user first.
