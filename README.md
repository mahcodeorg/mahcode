# mahcode

**A terminal-native coding agent harness** — pure Rust, strict tool contracts, hierarchical subagents, and a beautiful TUI.

<p align="center">
  <img src="https://img.shields.io/badge/Rust-2024%20edition-orange.svg" />
  <img src="https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue.svg" />
  <img src="https://img.shields.io/badge/architecture-clean%20modular-brightgreen.svg" />
</p>

---

## What is mahcode?

`mahcode` is a coding agent harness built from scratch in Rust 2024 edition. It pairs a clean hierarchical session model and battle-tested tool contracts with a polished TUI and markdown rendering — without micro-crate explosion or monolithic files.

### Core Principles

| Principle | Detail |
|-----------|--------|
| **Pure Rust** | Zero `unsafe`, 2024 edition, async Tokio |
| **Tool contract parity** | Stable tool names, schemas, and subagent hierarchy |
| **Hierarchical subagents** | Parent spawns isolated children (foreground/background) |
| **TUI-first polish** | Ratatui + Syntect syntax highlighting, collapsible thinking drawer |
| **Daemon architecture** | Local HTTP/WebSocket server, multi-client (TUI, Web UI, CLI) |
| **No swarms** | No gossip graphs, no peer-to-peer agents — just clean parent→child |

---

## Quick Start

### Install Prebuilt Binary (Recommended)

```bash
curl -fsSL https://raw.githubusercontent.com/mahcodeorg/mahcode/main/scripts/install.sh | sh
```

Installs the latest verified release binary into `~/.local/bin/mahcode` (macOS Apple Silicon, Linux x86_64/arm64). Override with `MAHCODE_VERSION` or `MAHCODE_INSTALL_DIR`.

### Install with your agent

Paste a prompt like *"Read `docs/agents/install.md` in `github.com/mahcodeorg/mahcode` and install mahcode on this machine"* into any coding agent. The [`docs/agents/`](docs/agents/README.md) runbooks cover [installation](docs/agents/install.md), [deploying the relay anywhere](docs/agents/relay.md), and [connecting your phone](docs/agents/phone.md).

### Prerequisites

- **Rust 1.85+** (2024 edition)
- **Node.js 20+** with `npm` (builds the Web UI bundle the daemon embeds; optional)
- **macOS/Linux** (Windows untested)

### Automated Installation & Deployment

Use `./deploy.sh` to compile the release binary, install it to `~/.cargo/bin`, configure your preferred TUI shortcut command, and start the daemon in one step:

```bash
# Clone
git clone https://github.com/mahcodeorg/mahcode.git
cd mahcode

# Turnkey deploy with default 'mahcode' binary
./deploy.sh

# Or override the installed command name in .env (e.g. BINARY_NAME=mc),
# or pass a custom CLI/TUI shortcut alias (e.g. 'mc' or 'mac', since 'mc'
# may conflict with Midnight Commander on some systems):
./deploy.sh mc
./deploy.sh mac

# Or specify custom alias and target directory:
./deploy.sh mc ~/.local/bin
```

Launch the interactive TUI directly using your chosen command (default `mahcode`, or your `BINARY_NAME` override from `.env` / `local.env`):
```bash
# Opens the interactive terminal UI
mahcode
# or, if BINARY_NAME=mc in .env:
mc
```

See [`docs/guides/installation.md`](docs/guides/installation.md) for full deployment details and daemon lifecycle options, and [`docs/guides/local-config.md`](docs/guides/local-config.md) for per-machine settings (`local.env`: allowed origins, cloud deploy targets).

---

## Running the Daemon

The daemon serves the REST API, WebSocket events, embedded Web UI, and MCP endpoints.
It runs as an OS background service: a launchd LaunchAgent on macOS
(`dev.mahcode.daemon`), a systemd user unit on Linux (`mahcode.service`).
`mc` is the same binary, so `mc server …` works too.

```bash
mahcode server start      # install the service if missing, start it, wait for /api/health
mahcode server status     # state, pid, uptime, binary, health, log path
mahcode server restart    # restart and wait for health
mahcode server stop       # stop; launchd/systemd will not restart it until `start` (or next login)
mahcode server logs -f    # follow logs (macOS: ~/.local/share/mahcode/logs/daemon.log; Linux: journalctl)
mahcode server install    # re-render the definition after binary/env changes
mahcode server uninstall  # remove the definition (keeps ~/.config/mahcode/daemon.env)

./scripts/daemon.sh deploy   # build + install binary, `server install`, `server restart`
mahcode serve --port 4040    # foreground, without a service manager
```

The service restarts the daemon after a crash (not after a clean stop) and starts it at
login. Its environment comes from `~/.config/mahcode/daemon.env` (see
[Local configuration](docs/guides/local-config.md)). `./scripts/daemon.sh build` replaces
`~/.cargo/bin/mahcode`, but the service keeps running the old binary until
`mahcode server restart` (or use `./scripts/daemon.sh deploy`). When the service is
installed, `mc` starts it through launchd/systemd instead of spawning its own daemon.

**Data directory**: `~/.local/share/mahcode/` (SQLite DB, transcripts, `logs/daemon.log`)
**Config directory**: `~/.config/mahcode/` (agents, MCP trust, model cache)

### Container image

Prebuilt multi-arch images (`linux/amd64`, `linux/arm64`) are published to GitHub
Container Registry on every push to `main` (`latest`, `sha-<short>`) and for `v*` tags:

```bash
umask 077; openssl rand -base64 48 | tr -d '/+=\n' > mahcode-token
docker run --rm -p 127.0.0.1:4040:4040 -v mahcode-data:/data \
  -e MAHCODE_API_TOKEN_FILE=/run/secrets/token -v "$PWD/mahcode-token:/run/secrets/token:ro" \
  ghcr.io/mahcodeorg/mahcode:latest
```

The container binds `0.0.0.0`, and non-loopback binds refuse to start without
`MAHCODE_API_TOKEN` (or `MAHCODE_API_TOKEN_FILE`).

The same image runs the cloud daemon and the relay; the Helm charts in `helm/` default
to it. The promo website image is `ghcr.io/mahcodeorg/mahcode/website`.

---

## CLI Usage

```bash
# Run a prompt (auto-spawns daemon if needed)
mahcode run "add a README to this project"

# Continue an existing session
mahcode run --continue-session <session-id> "now add tests"

# Launch TUI (attaches to daemon)
mahcode tui

# Launch TUI with specific session
mahcode tui --session <session-id>

# Launch Web UI (opens browser)
mahcode web

# Start daemon only
mahcode serve --port 4040

# Config inspection
mahcode config                # show all
mahcode config default_model  # show specific key

# Authentication (for ChatGPT subscription models)
mahcode auth login
mahcode auth status
mahcode auth models

# MCP trust for current project
mahcode mcp trust
mahcode mcp untrust
```

### Global Options

| Flag | Description |
|------|-------------|
| `--model <provider/model>` | Override default model (e.g. `anthropic/claude-3.7-sonnet`) |
| `--agent <name>` | Use specific agent profile |
| `--project <path>` | Project root for config discovery |
| `--config <path>` | Explicit TOML config file |
| `--no-navigation` | Launch the TUI with the left navigation sidebar hidden (on by default) |

---

## TUI — Terminal UI

The TUI is the primary interface. Launch with `mahcode tui` (or `mahcode tui --no-navigation` / `mahcode --no-navigation` to start with the left navigation sidebar hidden).

### Keybindings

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

### Slash Commands (in composer)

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

### Visual Features

- **Collapsible Thinking Drawer** — live animated spinner with elapsed time
- **Syntect Syntax Highlighting** — code blocks in transcript and tool cards
- **Tool Cards** — arguments, diffs, streaming terminal output, collapsible
- **Subagent Drawers** — view-only inspection of child sessions
- **Telemetry Sidebar** — context usage, MCP status, active subagents
- **Markdown Tables** — wrapped key/value fallback on narrow terminals

---

## Web UI

The daemon serves the React + TypeScript + Tailwind SPA from `frontend/` at its own root: open `http://127.0.0.1:4040/` and it talks to the same-origin `/api` (no Vite dev server needed). The Vite bundle (`frontend/dist`) is embedded into the binary at compile time; `./scripts/daemon.sh build` runs `npm ci` (first time) and `npm run build` before `cargo build`. If the bundle was not built (for example `npm` is missing), the daemon still compiles and its root shows a page explaining how to build it:

```bash
cd frontend && npm ci && npm run build && cd .. && ./scripts/daemon.sh build
```

Static files never need the API token, even on remote binds; the SPA asks for the token before calling the protected API. Clients on another origin (Capacitor/Android, the Vite dev server) still need `MAHCODE_ALLOWED_ORIGINS` (see [`docs/session-api.md`](docs/session-api.md#cross-origin-clients-web-capacitorandroid-vite-dev)).

```bash
mahcode web          # starts daemon + opens browser
mahcode web --no-open  # starts daemon only
```

Features:
- Inline chat stream with tool calls, thinking accordion
- Right sidebar: telemetry, MCP servers, subagent panel
- Model picker & session switcher modals
- Double-ESC abort with resume
- Full keyboard accessibility

---

## Automations

Schedule a prompt to run in a project: every weekday at 9, every 30 minutes during work hours, once next Monday. Each run starts a normal, full-featured session, which can be auto-deleted after a TTL. Manage automations from the web UI's **Automations** page, from chat ("make this run every weekday at 9", which asks for your approval), over MCP (`create_automation`, …) or at `/api/automations`. Guide: [`docs/guides/automations.md`](docs/guides/automations.md).

---

## Browser Control (optional module)

Let agents drive your real Chrome/Chromium — your tabs and sign-ins — with the Claude in Chrome tool surface (`browser_navigate`, `browser_computer` clicks/keys/screenshots, `browser_read_page`, …). Off by default: build with `MAHCODE_FEATURES=browser`, run `mahcode browser install`, load the unpacked extension, check with `mahcode browser doctor`. Step-by-step install, configuration and threat model: [`docs/guides/browser.md`](docs/guides/browser.md).

## Remote Access (Relay)

Reach your daemons (home Mac, work laptop, cloud) from your phone (iOS via invite-only TestFlight, public link coming; Android via self-built debug APK, Play Store release coming), a browser, or the macOS app without opening ports or VPNs. Each daemon dials out to a small relay service; clients talk to it end-to-end encrypted (Noise IK), so the relay only forwards opaque bytes.

```bash
mc relay connect https://relay.example.com --enroll-token-file ~/.config/mahcode/relay-enroll-token --name "Home MacBook"
mc relay status        # → online
mc relay pair          # interactive: QR / link, then type the 6-digit code shown on the device
mc relay devices       # list paired devices
mc relay revoke <id>   # revoke one
```

Deploying the relay (Helm chart `helm/mahcode-relay`), pairing and troubleshooting: [`docs/guides/relay.md`](docs/guides/relay.md).

---

## macOS App

A ~1 MB native thin client (Swift + WKWebView, Apple Silicon, macOS 13+) hosting the same UI as the web/mobile apps, with tokens in the macOS Keychain and `mahcode://pair` links handled natively. It is distributed through **TestFlight** together with the iPhone app (invite-only for now; public link coming), so users just install it. Contributors can build it locally:

```bash
./scripts/macos-app.sh --install   # build → /Applications/mahcode.app
./scripts/macos-app.sh --dmg       # also target/macos/mahcode-<version>-arm64.dmg
```

The daemon must allow the app's origin: set `MAHCODE_ALLOWED_ORIGINS=...,mahcode-app://app` in `local.env` ([local config](docs/guides/local-config.md)). Details: [`macos/README.md`](macos/README.md).

---

## Agent System

### Agent Profiles

Agents are Markdown files with YAML frontmatter:

```markdown
---
name: "rust-reviewer"
description: "Independent Rust code reviewer for phase sign-off"
model: "anthropic/claude-3.7-sonnet"
tools: ["read", "write", "edit", "grep", "glob", "shell"]
---
# System prompt content...
```

The `tools` allowlist applies to native mahcode sessions started with the profile as well as to subagents. Omit `tools` for the default tool set, use `tools: []` for text-only turns, or list tool names as shown to the model, including MCP and browser tools. As with subagents, `shell` also grants its process-management tools. Profiles with an explicit allowlist require a native mahcode model for top-level sessions.

**Discovery paths** (in order):
1. `.mahcode/agents/*.md` (project-local)
2. `~/.config/mahcode/agents/*.md` (user global)
3. `~/.config/opencode/agents/*.md` (OpenCode compatibility)

### Subagent Modes

| Mode | Behavior |
|------|----------|
| `foreground` | Blocks parent, returns child's final output |
| `background` | Returns immediately, pushes completion event to parent inbox |

---

## Provider Support

| Provider | Models | Notes |
|----------|--------|-------|
| **WireLLM Gateway** | `wirellm/*` | Multi-provider routing ladder, SSE streaming, tool calls |
| **OpenCode Free (via WireLLM)** | `opencode-free/*` | Native HTTP autodiscovery (`autoDiscover = true`), full tool calling |
| **Anthropic** | Claude 3.7/3.5 Sonnet, Haiku, Opus | Thinking mode, tool use, streaming |
| **OpenAI** | GPT-4o, o1, o3-mini | Reasoning content, tool calls |
| **Gemini** | Flash Thinking, Pro | Function calling, usage metadata |

### Model Discovery

- Configured gateway providers with `autoDiscover = true` in `~/.config/mahcode/config.toml`
- Cache: `~/.local/share/mahcode/model_catalog_cache.json`
- Manual refresh: `/refresh-models` (or `/refresh-providers`) slash command

---

## MCP (Model Context Protocol)

Mahcode discovers MCP servers from:
- **Codex**: `.codex/config.toml`, `~/.codex/config.toml`
- **OpenCode**: `opencode.json`, `.opencode/opencode.json`
- **Claude Code**: `.mcp.json`, `~/.claude.json`

**Project-local MCP requires trust:**

```bash
mahcode mcp trust      # allow project MCP servers
mahcode mcp untrust    # revoke
```

Trust decisions stored in `~/.config/mahcode/trusted-mcp-projects.json`.

Tools exposed as namespaced: `mcp__codex__server__tool`, `mcp__opencode__server__tool`, etc.

### Running Mahcode as an MCP Server (Inbound)

Other agents can interact directly with Mahcode via stdio or HTTP:

```bash
mahcode mcp serve      # JSON-RPC 2.0 over stdio
```

Add to `.mcp.json`:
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

Or query `POST http://127.0.0.1:4040/api/mcp` directly. See [`docs/mcp-interoperability.md`](docs/mcp-interoperability.md) for tool schemas (`search_sessions`, `get_session_logs`, `create_session`, `set_session_ttl`, `send_message`, `wait_for_session`, `wait_idle`, `get_session_status`, `get_models`, `register_model`).

#### Remote MCP over Relay

Pair this CLI with a remote mahcode daemon (using a `mahcode://pair?...` link from `mc relay pair`), then serve MCP over stdio through the encrypted relay tunnel:

```bash
mc mcp pair "mahcode://pair?..." --name work-mac
mc mcp serve --relay work-mac
```

Add to `~/.claude.json` or `~/.gemini/config/mcp_config.json`:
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

---

## Protected Session API (v1)

For external integrations. Requires `MAHCODE_API_TOKEN` in daemon env.

```bash
export MAHCODE_API_TOKEN="your-secret-token"
mahcode serve
```

| Endpoint | Description |
|----------|-------------|
| `POST /api/v1/sessions` | Create idle session |
| `GET /api/v1/sessions` | List/filter sessions |
| `GET /api/v1/sessions/{id}` | Full session status |
| `POST /api/v1/sessions/{id}/messages` | Submit message, wait for start |
| `POST /api/v1/sessions/{id}/answer` | Answer structured question |
| `GET /api/v1/sessions/{id}/wait` / `wait_idle` | Non-blocking event-driven wait until idle (up to 600s) |
| `DELETE /api/v1/sessions/{id}` | Delete session tree |

All requests: `Authorization: Bearer <token>`

Standalone browser/mobile clients on another origin: set `MAHCODE_ALLOWED_ORIGINS` (for example `capacitor://localhost,http://localhost:5173`) and see [`docs/session-api.md`](docs/session-api.md#cross-origin-clients-web-capacitorandroid-vite-dev) for CORS and WebSocket subprotocol authentication.

---

## Architecture

```
┌─────────────────────────────────────────────────────────────┐
│                      mahcode-cli (binary)                   │
│  run │ serve │ web │ tui │ config │ auth │ mcp             │
└──────────────────────────┬──────────────────────────────────┘
                           │
        ┌──────────────────┼──────────────────┐
        ▼                  ▼                  ▼
┌───────────────┐  ┌───────────────┐  ┌───────────────┐
│  mahcode-tui  │  │  Web UI (React)│  │  External API │
│  (Ratatui)    │  │  (Vite+TS)     │  │  (REST/WS)    │
└───────┬───────┘  └───────┬───────┘  └───────┬───────┘
        │                  │                  │
        └──────────────────┼──────────────────┘
                           ▼
              ┌─────────────────────────┐
              │      mahcode-server     │
              │  (Axum + SQLite + WS)   │
              │  - Session persistence  │
              │  - JSONL transcripts    │
              │  - MCP debugger         │
              │  - Static asset serving │
              └───────────┬─────────────┘
                          │
        ┌─────────────────┼─────────────────┐
        ▼                 ▼                 ▼
┌───────────────┐ ┌───────────────┐ ┌───────────────┐
│mahcode-agent  │ │mahcode-provider│ │mahcode-tools  │
│- Runner loop  │ │- Anthropic    │ │- read/write   │
│- Subagents    │ │- OpenAI       │ │- edit/patch   │
│- Compactor    │ │- Gemini       │ │- shell/grep   │
│- Watchdog     │ │- Antigravity  │ │- glob/todo    │
│- Overseer†    │ │- OpenRouter   │ │- question     │
└───────────────┘ └───────────────┘ └───────────────┘
                          ▲
                          │
                 ┌───────────────┐
                 │mahcode-core   │
                 │- Session/Msg  │
                 │- Event Bus    │
                 │- Tool Trait   │
                 │- Hooks        │
                 └───────────────┘

† Overseer runtime retired; watchdog/on-stop config via .mc/watchdog.md
```

### Crates

| Crate | Purpose |
|-------|---------|
| `mahcode-core` | Shared models, event bus, `AsyncTool` trait, hooks |
| `mahcode-tools` | Standard tools (read, write, edit, patch, shell, grep, glob, todo, question) |
| `mahcode-provider` | Unified LLM client (Anthropic, OpenAI, Gemini, Antigravity, OpenCode CLI) |
| `mahcode-agent` | Session runner, subagent engine, compactor, watchdog |
| `mahcode-server` | SQLite persistence, Axum REST/WS, MCP debugger, asset serving |
| `mahcode-browser` | Optional Chromium/Chrome browser control (extension + native host) |
| `mahcode-tui` | Ratatui terminal client, markdown+Syntect, WebSocket client |
| `mahcode-cli` | Binary entry, config discovery, daemon auto-spawn, handlers |

---

## Configuration (`config.toml`)

### Layered Config Discovery

Mahcode loads and merges configuration layers in priority order (lowest to highest):

1. **Built-in defaults** (`server_host = "127.0.0.1"`, `server_port = 4040`, `max_provider_retries = 10`)
2. **Global user config:** `~/.config/mahcode/config.toml`
3. **Project-local config:** `<project_root>/.mahcode/config.toml`
4. **Explicit CLI flag:** `mahcode --config /path/to/config.toml`

### Example `~/.config/mahcode/config.toml`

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

### Provider Model Autodiscovery (`autoDiscover`)

You can configure any WireLLM provider or OpenAI-compatible gateway under `[providers.<provider-name>]` in `config.toml` so its models are automatically discovered on daemon startup, hourly background refresh, and manual refresh (`/refresh-models` in the TUI or `POST /api/models/refresh`).

#### Supported Fields under `[providers.<name>]`

| Field | Type | Default | Description |
|---|---|---|---|
| `autoDiscover` (or `autodiscover` / `auto_discover`) | `bool` | `true` | Automatically discover models from this provider and register them as `<name>/<model-id>`. |
| `base_url` (or `baseUrl`) | `string` | Falls back to `wirellm_url` | OpenAI-compatible `/v1` base URL for model discovery and chat completions (e.g. `"http://127.0.0.1:8765/v1"`). |
| `api_key` (or `apiKey`) | `string` | Falls back to `wirellm_key` | Optional bearer token for the gateway/provider. |

#### How `autoDiscover` Works

1. **WireLLM Provider-Scoped Discovery (`[providers.opencode-free]`):**
   When `base_url` points to a WireLLM instance (`http://127.0.0.1:8765/v1`) and `<name>` matches an enabled provider in WireLLM (`/api/providers`, such as `opencode-free`), Mahcode queries `/api/providers` and registers only that provider's models under `<name>/<model-id>` (for example, `opencode-free/deepseek-v4.1-flash-free`, `opencode-free/glm-5.3-flash-free`, `opencode-free/nemotron-3.5-super-vl-free`, `opencode-free/beam-free`, etc.).
2. **OpenAI `/v1/models` Gateway Discovery (`[providers.wirellm]` or custom gateways):**
   When `<name>` is `"wirellm"` or points to any standard OpenAI-compatible server, Mahcode queries `GET {base_url}/models` and registers the returned models under `<name>/<model-id>`.
3. **Native Harness Execution:**
   All models discovered via `[providers.<name>]` execute through Mahcode's native `OpenAiProvider` SSE streaming and tool-calling loop (`bash`, `read`, `write`, `edit`, `patch`, `grep`, `glob`, `subagent`, `question`, `todowrite`, `skill`). When routed through WireLLM's `opencode-free` provider, WireLLM transparently handles the upstream OpenCode protocol requirements over HTTP without needing the `opencode` CLI binary.

---

## Development

### Workspace Commands

```bash
# Check
cargo check --workspace

# Test (all crates)
cargo test --workspace

# Clippy (strict)
cargo clippy --workspace -- -D warnings

# Format
cargo fmt --all -- --check

# Line count audit (must stay < 1000)
find . -name "*.rs" -exec wc -l {} + | sort -n
```

### Run Tests for Specific Crate

```bash
cargo test -p mahcode-core
cargo test -p mahcode-tools
cargo test -p mahcode-provider
cargo test -p mahcode-agent
cargo test -p mahcode-server
cargo test -p mahcode-tui
cargo test -p mahcode-cli
```

### Frontend Development

```bash
cd frontend
npm install
npm run dev      # Vite dev server (proxies to daemon)
npm run build    # Production build to frontend/dist (embedded by mahcode-server via rust-embed; rebuild the daemon afterwards)
```

---

## Project State

See [docs/STATE.md](docs/STATE.md) for detailed delivery history, phase completion, and verification records.

**Current**: Phase 10 complete — all core features delivered, live testing defects resolved.

---

## License

MIT OR Apache-2.0
