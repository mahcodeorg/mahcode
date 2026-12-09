<div align="center">

# mahcode

**A pure-Rust coding agent harness and terminal workspace — one daemon, many engines, every surface.**

[![CI](https://github.com/mahcodeorg/mahcode/actions/workflows/ci.yml/badge.svg)](https://github.com/mahcodeorg/mahcode/actions/workflows/ci.yml)
[![Latest Release](https://img.shields.io/github/v/release/mahcodeorg/mahcode)](https://github.com/mahcodeorg/mahcode/releases)
[![License](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue.svg)](#license)
[![GHCR](https://img.shields.io/badge/ghcr.io-mahcodeorg%2Fmahcode-blue?logo=docker)](https://github.com/mahcodeorg/mahcode/pkgs/container/mahcode)

Website: coming soon · [Agent Runbooks](docs/agents/README.md) · [Releases](https://github.com/mahcodeorg/mahcode/releases) · [Install Guide](docs/guides/installation.md)

</div>

---

## Why mahcode

- **Bring your own engines & keys:** Add Anthropic, OpenAI (API keys or ChatGPT subscription), Gemini, OpenRouter, or local OpenAI-compatible gateways via `config.toml`; Claude Code, Codex, and Antigravity appear as engines automatically when their CLIs are installed.
- **One Rust daemon, zero bloat:** Built from scratch in Rust 2024 edition (async Tokio, Axum, SQLite) serving REST, WebSocket, embedded Web UI, and MCP from a single binary — without micro-crate explosion or monolithic files.
- **Many coding agents & engines:** Run native LLM providers or spawn hierarchical foreground and background subagents with strict tool contracts and markdown/YAML agent profiles (no peer-to-peer swarm graphs).
- **MCP control plane:** Discover project and user MCP servers (Codex, OpenCode, Claude Code) with explicit project trust, and expose `mahcode` itself as an inbound MCP server over stdio, HTTP, or an encrypted relay.
- **TUI + Web + Mobile + macOS:** Polished Ratatui terminal UI with Syntect syntax highlighting, an embedded React + Tailwind Web UI, a native ~1 MB macOS thin client, and iPhone/Android apps.
- **Self-hosted E2E-encrypted relay:** Reach your home, work, or cloud daemons from anywhere over Noise IK end-to-end encryption without opening ports or running a VPN.
- **Automations:** Schedule prompts on cron or one-shot timers that run full-featured sessions with optional TTL cleanup.
- **Optional browser control:** Let agents drive your real Chrome/Chromium (tabs, sign-ins, clicks, screenshots) behind an opt-in build feature (`MAHCODE_FEATURES=browser`).

---

## Architecture

```mermaid
flowchart TB
  subgraph Clients
    TUI["mahcode-tui (Ratatui)"]
    WEB["Web UI (React + Tailwind)"]
    APPS["macOS / iOS / Android"]
    EXT["External MCP / REST"]
  end

  RELAY["Self-Hosted Relay (Noise IK E2E)"]
  SRV["mahcode-server (Axum · SQLite · WS · MCP)"]

  subgraph Engine
    AGENT["mahcode-agent (Runner · Subagents · Compactor · Watchdog)"]
    PROV["mahcode-provider (LLM Gateways & Engines)"]
    TOOLS["mahcode-tools (Files · Shell · Search · Browser)"]
  end

  CORE["mahcode-core (Session/Msg · Event Bus · AsyncTool · Hooks)"]

  TUI --> SRV
  WEB --> SRV
  EXT --> SRV
  APPS -.->|"local or"| RELAY
  RELAY --> SRV
  SRV --> AGENT
  SRV --> PROV
  SRV --> TOOLS
  AGENT --> CORE
  PROV --> CORE
  TOOLS --> CORE
```

<details>
<summary><strong>Workspace crates &amp; responsibilities</strong></summary>

| Crate | Purpose |
|-------|---------|
| `mahcode-core` | Shared models, event bus, `AsyncTool` trait, hooks |
| `mahcode-tools` | Standard tools (`read`, `write`, `edit`, `patch`, `shell`, `grep`, `glob`, `todo`, `question`) |
| `mahcode-provider` | Unified LLM client (Anthropic, OpenAI, Gemini, Antigravity, OpenCode CLI) |
| `mahcode-agent` | Session runner, subagent engine, compactor, watchdog |
| `mahcode-server` | SQLite persistence, Axum REST/WS, MCP debugger, static asset serving |
| `mahcode-browser` | Optional Chromium/Chrome browser control (extension + native host) |
| `mahcode-tui` | Ratatui terminal client, markdown + Syntect, WebSocket client |
| `mahcode-cli` | Binary entry, config discovery, daemon auto-spawn, CLI handlers |

</details>

---

## Quick start

### 1. Agent-first install (recommended if you use a coding agent)

Paste a prompt like this into any coding agent:

> Read `docs/agents/install.md` in `github.com/mahcodeorg/mahcode` and install mahcode on this machine.

The [`docs/agents/`](docs/agents/README.md) runbooks cover:
- [Installing mahcode CLI + daemon](docs/agents/install.md)
- [Deploying the relay anywhere & enrolling this machine](docs/agents/relay.md)
- [Connecting an iPhone, Android phone, or macOS app](docs/agents/phone.md)

### 2. Prebuilt binary (one-liner)

```bash
curl -fsSL https://raw.githubusercontent.com/mahcodeorg/mahcode/main/scripts/install.sh | sh
```

Installs the latest verified release binary into `~/.local/bin/mahcode` (macOS Apple Silicon `arm64`, Linux `x86_64`/`arm64`). Override with `MAHCODE_VERSION` or `MAHCODE_INSTALL_DIR`, or download tarballs directly from [GitHub Releases](https://github.com/mahcodeorg/mahcode/releases) (`v1.1.0` live).

### 3. Docker

Prebuilt multi-arch images (`linux/amd64`, `linux/arm64`) are published to GHCR on every push to `main` (`latest`, `sha-<short>`) and on `v*` tags:

```bash
umask 077; openssl rand -base64 48 | tr -d '/+=\n' > mahcode-token
docker run --rm -p 127.0.0.1:4040:4040 -v mahcode-data:/data \
  -e MAHCODE_API_TOKEN_FILE=/run/secrets/token -v "$PWD/mahcode-token:/run/secrets/token:ro" \
  ghcr.io/mahcodeorg/mahcode:latest
```

The container binds `0.0.0.0`, and non-loopback binds refuse to start without `MAHCODE_API_TOKEN` or `MAHCODE_API_TOKEN_FILE`. The same image runs both the cloud daemon and the relay (Helm charts in `helm/` default to it).

### 4. From source (`./deploy.sh`)

Prerequisites: **Rust 1.85+** (2024 edition), **Node.js 20+** with `npm` (optional, builds the embedded Web UI bundle), **macOS or Linux** (Windows untested).

```bash
git clone https://github.com/mahcodeorg/mahcode.git
cd mahcode

# Compile release binary, install to ~/.cargo/bin, configure shortcut, and start daemon
./deploy.sh

# Or choose a custom CLI/TUI alias (e.g. 'mc' or 'mac') and optional target dir
./deploy.sh mc
./deploy.sh mc ~/.local/bin
```

Launch the interactive TUI with `mahcode` (or your `BINARY_NAME` alias from `.env` / `local.env`, such as `mc`). See [`docs/guides/installation.md`](docs/guides/installation.md) and [`docs/guides/local-config.md`](docs/guides/local-config.md) for full lifecycle options and per-machine settings.

---

## Feature tour

### TUI (Terminal UI)

The TUI is the primary terminal interface (`mahcode tui`, or `mahcode tui --no-navigation` to start with the sidebar hidden):

- **Collapsible Thinking Drawer** — live animated spinner with elapsed time
- **Syntect Syntax Highlighting** — code blocks in transcript and tool cards
- **Tool Cards** — arguments, diffs, streaming terminal output, collapsible
- **Subagent Drawers** — view-only inspection of child sessions
- **Telemetry Sidebar** — context usage, MCP status, active subagents
- **Markdown Tables** — wrapped key/value fallback on narrow terminals

<details>
<summary><strong>TUI keybindings &amp; composer slash commands</strong></summary>

#### Keybindings

| Key | Action |
|-----|--------|
| `Esc` | Abort current turn |
| `Backspace` / `Delete` / `d` / `x` | Delete selected session (when sidebar is focused) |
| `Ctrl+C` | Quit TUI |
| `Ctrl+Shift+C` | Copy selection to clipboard |
| `Ctrl+V` | Paste from clipboard |
| `Tab` | Focus next panel (composer → sidebar → transcript) |
| `↑/↓` | Navigate sessions sidebar / transcript |
| `Enter` | Send message / confirm modal |
| `/` | Open command palette |

#### Slash Commands (in composer)

| Command | Description |
|---------|-------------|
| `/models` | Model picker modal |
| `/sessions` | Session switcher modal |
| `/compact` | Force context compaction |
| `/clear` | Clear transcript view |
| `/help` | Show help |
| `/rename` | Rename current session |
| `/navigation [on\|off]` | Toggle the left navigation sidebar (aliases: `/nav`, `/sidebar`; default `on`, or `Ctrl+B`) |
| `/refresh-models` | Force refresh model providers and cache |

</details>

### Web UI

The daemon embeds and serves a React + TypeScript + Tailwind SPA (`frontend/`) at `http://127.0.0.1:4040/` (`mahcode web`, or `mahcode web --no-open`):

- Inline chat stream with tool calls and thinking accordion
- Right sidebar with telemetry, MCP servers, and subagent panel
- Model picker, session switcher modals, double-ESC abort with resume, full keyboard accessibility
- Static assets never require the API token; the SPA prompts for the token before calling protected APIs. Cross-origin clients (Capacitor/Android, Vite dev server) require `MAHCODE_ALLOWED_ORIGINS` (see [`docs/session-api.md`](docs/session-api.md#cross-origin-clients-web-capacitorandroid-vite-dev)).

<details>
<summary><strong>Rebuilding the embedded Web UI bundle</strong></summary>

`./scripts/daemon.sh build` runs `npm ci` and `npm run build` before `cargo build`. If `npm` is missing, the daemon still compiles and serves a fallback page explaining how to build `frontend/dist`:

```bash
cd frontend && npm ci && npm run build && cd .. && ./scripts/daemon.sh build
```

</details>

### Mobile & Desktop Apps

- **iPhone & macOS:** A ~1 MB native macOS thin client (Swift + WKWebView, Apple Silicon, macOS 13+) and the iPhone app share the Web/mobile UI with Keychain token storage and `mahcode://pair` link handling. Both are distributed via **TestFlight** (invite-only; public link coming). Contributors can build the macOS app locally with `./scripts/macos-app.sh --install` or `--dmg` (requires `MAHCODE_ALLOWED_ORIGINS=...,mahcode-app://app` in `local.env`; see [`macos/README.md`](macos/README.md)).
- **Linux:** A native Rust + WebKitGTK thin client (`mahcode-gui`, GTK3 + `webkit2gtk-4.1`) that loads the daemon Web UI without launching Chromium. Build and install with `./scripts/linux-app.sh --install` (or `./scripts/reload-all.sh`, which detects macOS vs Linux automatically), or use `./scripts/linux-chrome-app.sh` for an isolated, extension-free Chrome profile; see [`linux/README.md`](linux/README.md).
- **Android:** Your coding agent can build and install the APK directly over USB (see [`docs/agents/phone.md`](docs/agents/phone.md)); Play Store release coming.

### Remote Access (Relay)

Reach your daemons (home Mac, work laptop, cloud) from your phone, browser, or macOS app without opening ports or VPNs. Each daemon dials out to a small relay service; clients communicate end-to-end encrypted (**Noise IK**), so the relay only forwards opaque bytes.

```bash
mc relay connect https://relay.example.com --enroll-token-file ~/.config/mahcode/relay-enroll-token --name "Home MacBook"
mc relay status        # → online
mc relay pair          # interactive: QR / link, then type the 6-digit code shown on the device
mc relay devices       # list paired devices
mc relay revoke <id>   # revoke one
```

Deploying the relay (`helm/mahcode-relay`), pairing, and troubleshooting: [`docs/guides/relay.md`](docs/guides/relay.md).

### Automations

Schedule a prompt to run in a project — every weekday at 9, every 30 minutes during work hours, or once next Monday. Each run starts a full-featured session (with optional TTL auto-cleanup). Manage automations from the Web UI, from chat, over MCP (`create_automation`, …), or via `/api/automations`. Guide: [`docs/guides/automations.md`](docs/guides/automations.md).

### Browser Control (optional module)

Let agents drive your real Chrome/Chromium — your tabs and sign-ins — with browser tools (`browser_navigate`, `browser_computer` clicks/keys/screenshots, `browser_read_page`, …). Off by default: build with `MAHCODE_FEATURES=browser`, run `mahcode browser install`, load the unpacked extension, and verify with `mahcode browser doctor`. Guide & threat model: [`docs/guides/browser.md`](docs/guides/browser.md).

### Hierarchical Agents & Subagents

Agents are Markdown files with YAML frontmatter (`name`, `description`, optional `model`, `tools` allowlist, and system prompt). Discovery order:

1. `.mahcode/agents/*.md` (project-local)
2. `~/.config/mahcode/agents/*.md` (user global)
3. `~/.config/opencode/agents/*.md` (OpenCode compatibility)

Subagents run in **foreground** (blocks parent, returns final output) or **background** (returns immediately, pushes completion event to parent inbox).

<details>
<summary><strong>Example agent profile &amp; tool allowlist rules</strong></summary>

```markdown
---
name: "rust-reviewer"
description: "Independent Rust code reviewer for phase sign-off"
model: "anthropic/claude-3.7-sonnet"
tools: ["read", "write", "edit", "grep", "glob", "shell"]
---
# System prompt content...
```

Omit `tools` for the default tool set, use `tools: []` for text-only turns, or list tool names as shown to the model (including MCP and browser tools). Granting `shell` also grants its process-management tools. Profiles with an explicit allowlist require a native mahcode model for top-level sessions.

</details>

### MCP (Model Context Protocol)

`mahcode` discovers outbound MCP servers from **Codex** (`.codex/config.toml`, `~/.codex/config.toml`), **OpenCode** (`opencode.json`, `.opencode/opencode.json`), and **Claude Code** (`.mcp.json`, `~/.claude.json`), gated by explicit project trust (`mahcode mcp trust` / `mahcode mcp untrust`, stored in `~/.config/mahcode/trusted-mcp-projects.json`).

It also runs as an inbound MCP server (`mahcode mcp serve` over stdio, `POST http://127.0.0.1:4040/api/mcp`, or remotely over relay via `mc mcp pair` + `mc mcp serve --relay <name>`). Full schemas: [`docs/mcp-interoperability.md`](docs/mcp-interoperability.md).

<details>
<summary><strong>Inbound &amp; remote MCP configuration examples</strong></summary>

Add local stdio MCP to `.mcp.json`:
```json
{
  "mcpServers": {
    "mahcode": {
      "command": "mahcode",
      "args": ["mcp", "serve"]
    }
  }
}
```

Pair and serve MCP over an encrypted relay tunnel:
```bash
mc mcp pair "mahcode://pair?..." --name work-mac
mc mcp serve --relay work-mac
```

```json
{
  "mcpServers": {
    "mahcode-remote": {
      "command": "mc",
      "args": ["mcp", "serve", "--relay", "work-mac"]
    }
  }
}
```

</details>

### Daemon, CLI & Protected Session API

The daemon runs as an OS background service — a launchd LaunchAgent on macOS (`dev.mahcode.daemon`) or a systemd user unit on Linux (`mahcode.service`). Manage it with `mahcode server start|status|restart|stop|logs|install|uninstall` (or `mc server …`), or `./scripts/daemon.sh deploy`.

- **Data directory:** `~/.local/share/mahcode/` (SQLite DB, transcripts, `logs/daemon.log`)
- **Config directory:** `~/.config/mahcode/` (`daemon.env`, agents, MCP trust, model cache)

<details>
<summary><strong>Full CLI reference &amp; global options</strong></summary>

```bash
# Run a prompt (auto-spawns daemon if needed)
mahcode run "add a README to this project"
mahcode run --continue-session <session-id> "now add tests"

# Launch TUI (attaches to daemon)
mahcode tui
mahcode tui --session <session-id>

# Launch Web UI
mahcode web

# Foreground daemon without service manager
mahcode serve --port 4040

# Daemon OS service lifecycle
mahcode server start
mahcode server status
mahcode server restart
mahcode server stop
mahcode server logs -f
mahcode server install
mahcode server uninstall

# Config inspection
mahcode config
mahcode config default_model

# Authentication (for ChatGPT subscription models — see docs/guides/chatgpt-subscription.md)
mahcode auth login
mahcode auth status
mahcode auth models

# MCP trust for current project
mahcode mcp trust
mahcode mcp untrust
```

#### Global Options

| Flag | Description |
|------|-------------|
| `--model <provider/model>` | Override default model (e.g. `anthropic/claude-3.7-sonnet`) |
| `--agent <name>` | Use specific agent profile |
| `--project <path>` | Project root for config discovery |
| `--config <path>` | Explicit TOML config file |
| `--no-navigation` | Launch the TUI with the left navigation sidebar hidden (on by default) |

</details>

<details>
<summary><strong>Protected Session API (v1)</strong></summary>

For external integrations. Requires `MAHCODE_API_TOKEN` (or `MAHCODE_API_TOKEN_FILE`) in the daemon environment; send `Authorization: Bearer <token>` on all requests. Full spec: [`docs/session-api.md`](docs/session-api.md).

| Endpoint | Description |
|----------|-------------|
| `POST /api/v1/sessions` | Create idle session |
| `GET /api/v1/sessions` | List/filter sessions |
| `GET /api/v1/sessions/{id}` | Full session status |
| `POST /api/v1/sessions/{id}/messages` | Submit message, wait for start |
| `POST /api/v1/sessions/{id}/answer` | Answer structured question |
| `GET /api/v1/sessions/{id}/wait` / `wait_idle` | Non-blocking event-driven wait until idle (up to 600s) |
| `DELETE /api/v1/sessions/{id}` | Delete session tree |

</details>

---

## Providers & configuration

Configure your preferred LLM API keys, OpenAI-compatible gateways, or ChatGPT subscription login in `~/.config/mahcode/config.toml`, or use installed CLI engines (Claude Code, Codex, Antigravity). Claude Code sessions that keep asking for `/login` after ~8–10 hours: use a long-lived `claude setup-token` token — see [`docs/guides/claude-code-login.md`](docs/guides/claude-code-login.md).

| Provider | Models | Notes |
|----------|--------|-------|
| **WireLLM Gateway** | `wirellm/*` | Multi-provider routing ladder, SSE streaming, tool calls |
| **OpenCode Free (via WireLLM)** | `opencode-free/*` | Native HTTP autodiscovery (`autoDiscover = true`), full tool calling |
| **Anthropic** | Claude 3.7/3.5 Sonnet, Haiku, Opus | Thinking mode, tool use, streaming |
| **OpenAI** | GPT-4o, o1, o3-mini | Reasoning content, tool calls; ChatGPT subscription login supported ([guide](docs/guides/chatgpt-subscription.md)) |
| **Gemini** | Flash Thinking, Pro | Function calling, usage metadata |

### Layered Config Discovery (`config.toml`)

Configuration layers merge in priority order (lowest to highest):
1. **Built-in defaults** (`server_host = "127.0.0.1"`, `server_port = 4040`, `max_provider_retries = 10`)
2. **Global user config:** `~/.config/mahcode/config.toml`
3. **Project-local config:** `<project_root>/.mahcode/config.toml`
4. **Explicit CLI flag:** `mahcode --config /path/to/config.toml`

Model discovery cache lives at `~/.local/share/mahcode/model_catalog_cache.json`; refresh manually with `/refresh-models` (or `/refresh-providers`) in the TUI or `POST /api/models/refresh`.

<details>
<summary><strong>Example <code>~/.config/mahcode/config.toml</code> &amp; <code>autoDiscover</code> reference</strong></summary>

```toml
wirellm_url = "http://127.0.0.1:8765/v1"
default_model = "wirellm/main"

# Autodiscover models from a specific WireLLM provider (e.g. built-in opencode-free)
[providers.opencode-free]
base_url = "http://127.0.0.1:8765/v1"
autoDiscover = true

# Optional: autodiscover all models exposed by WireLLM's /v1/models endpoint
# [providers.wirellm]
# base_url = "http://127.0.0.1:8765/v1"
# autoDiscover = true

# Explicitly configured static models
[models."wirellm/main"]
name = "WireLLM Main"

[models."LocalPC/qwen"]
name = "Local PC Qwen"
context_window_tokens = 262144
```

#### Supported Fields under `[providers.<name>]`

| Field | Type | Default | Description |
|---|---|---|---|
| `autoDiscover` (or `autodiscover` / `auto_discover`) | `bool` | `true` | Automatically discover models from this provider and register them as `<name>/<model-id>`. |
| `base_url` (or `baseUrl`) | `string` | Falls back to `wirellm_url` | OpenAI-compatible `/v1` base URL for model discovery and chat completions (e.g. `"http://127.0.0.1:8765/v1"`). |
| `api_key` (or `apiKey`) | `string` | Falls back to `wirellm_key` | Optional bearer token for the gateway/provider. |

#### How `autoDiscover` Works

1. **WireLLM Provider-Scoped Discovery (`[providers.opencode-free]`):** When `base_url` points to a WireLLM instance (`http://127.0.0.1:8765/v1`) and `<name>` matches an enabled provider in WireLLM (`/api/providers`, such as `opencode-free`), Mahcode queries `/api/providers` and registers only that provider's models under `<name>/<model-id>`.
2. **OpenAI `/v1/models` Gateway Discovery (`[providers.wirellm]` or custom gateways):** When `<name>` is `"wirellm"` or points to any standard OpenAI-compatible server, Mahcode queries `GET {base_url}/models` and registers the returned models under `<name>/<model-id>`.
3. **Native Harness Execution:** All models discovered via `[providers.<name>]` execute through Mahcode's native `OpenAiProvider` SSE streaming and tool-calling loop (`bash`, `read`, `write`, `edit`, `patch`, `grep`, `glob`, `subagent`, `question`, `todowrite`, `skill`).

</details>

---

## Contributing

Contributions are welcome. Follow the workspace rules and gates in [`AGENTS.md`](AGENTS.md) (file size cap `< 1,000` lines, separated tests, naming hygiene), and check [`docs/STATE.md`](docs/STATE.md) for current delivery history.

### Gates & Workspace Commands

```bash
cargo check --workspace
cargo test --workspace
cargo clippy --workspace -- -D warnings
cargo fmt --all -- --check
find . -name "*.rs" -exec wc -l {} + | sort -n   # every .rs file must stay < 1000 lines
./scripts/check-naming.sh                        # naming hygiene check (AGENTS.md §3E)
```

<details>
<summary><strong>Crate-scoped tests &amp; frontend development</strong></summary>

```bash
cargo test -p mahcode-core
cargo test -p mahcode-tools
cargo test -p mahcode-provider
cargo test -p mahcode-agent
cargo test -p mahcode-server
cargo test -p mahcode-tui
cargo test -p mahcode-cli
```

```bash
cd frontend
npm install
npm run dev      # Vite dev server (proxies to daemon)
npm run build    # Production build to frontend/dist (embedded by mahcode-server)
```

</details>

### Versioning & Releases

Root [`VERSION`](VERSION) (`X.Y.Z`) and [`BUILD_NUMBER`](BUILD_NUMBER) are the single source of truth — never edit version numbers by hand in manifests. Releases are cut with `./scripts/release.sh [minor|patch|major]` (default `minor`), which bumps versions, runs all gates, commits, tags `vX.Y.Z`, and pushes. See [`AGENTS.md` §5](AGENTS.md#5-versioning--releases) for full details.

---

## License

Dual-licensed under **MIT** OR **Apache-2.0**. See [`LICENSE-MIT`](LICENSE-MIT) and [`LICENSE-APACHE`](LICENSE-APACHE).
