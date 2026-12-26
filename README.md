<div align="center">

# mahcode

**A lightweight pure-Rust agent daemon for Project Bots — dedicated bots that keep their own context, delegate coding to worker sessions, and are controlled over MCP.**

[![CI](https://github.com/mahcodeorg/mahcode/actions/workflows/ci.yml/badge.svg)](https://github.com/mahcodeorg/mahcode/actions/workflows/ci.yml)
[![Latest Release](https://img.shields.io/github/v/release/mahcodeorg/mahcode)](https://github.com/mahcodeorg/mahcode/releases)
[![License](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue.svg)](#license)
[![GHCR](https://img.shields.io/badge/ghcr.io-mahcodeorg%2Fmahcode-blue?logo=docker)](https://github.com/mahcodeorg/mahcode/pkgs/container/mahcode)

[Website](https://mahcode.nchanged.eu) · [Agent Runbooks](docs/agents/README.md) · [Releases](https://github.com/mahcodeorg/mahcode/releases) · [Install Guide](docs/guides/installation.md)

</div>

---

## Why mahcode

- **Project Bots first:** Keep persistent, role-scoped chat bots bound to a project — as many as you like. Each bot is a regular session under the hood with its own charter, avatar, model, and settings — you just keep chatting with it.
- **Worry-free context:** Each bot can keep a **Bot Context** page of lasting facts (updated silently in the background) paired with **lossless split-tail compaction** that summarizes older history while keeping recent turns verbatim across native and CLI engines.
- **Personal bots:** Bots that belong to a person instead of a project, each in its own folder. The person you invite chats with theirs on Telegram and does not install anything from mahcode.
- **Automatic wake-ups & worker sessions:** Bots delegate coding to worker sessions in fresh git worktrees. The daemon wakes the bot automatically when a worker finishes or needs input — event-driven, no polling.
- **Bot-to-bot messaging:** Because every bot is a session, bots can steer, queue, and message one another directly with `send_message`.
- **Telegram:** Put one `@BotFather` bot in front of your Project Bots over long-polling (no public address needed) with single-use linking codes. Bots send you messages with the `send_telegram` tool and your replies route back to the bot that sent them. Manage it from **Settings → Integrations → Telegram**.
- **MCP first:** `mahcode` is a full inbound MCP server (`mahcode mcp serve` over stdio, `POST http://127.0.0.1:4040/api/mcp` over HTTP/NDJSON, or remotely over the encrypted relay). It also discovers outbound MCP servers from project and user configs gated by `mahcode mcp trust`.
- **Self-hosted E2E relay:** Reach your daemons from anywhere over **Noise IK** end-to-end encryption without opening ports or running a VPN.
- **Every surface:** Ratatui TUI, embedded React + Tailwind Web UI, native macOS thin app, Linux WebKitGTK thin client, and iOS/Android apps.
- **Automations:** Schedule prompts on cron, interval, or one-shot timers — either spawning a fresh session or pinging a live Project Bot via `target_bot_id`.
- **Optional browser control:** Drive your real Chrome/Chromium (tabs, sign-ins, clicks, screenshots) behind an opt-in build feature (`MAHCODE_FEATURES=browser`).

---

## Meet the bots

mahcode ships with **46 animated bot avatar strips** (`avatar:200`–`avatar:245`) in [`frontend/src/assets/bot-animated/`](frontend/src/assets/bot-animated/). Each WebP strip holds six expressions (`idle`, `blink`, `thinking`, `happy`, `question`, `sleepy`) on `#12141A`. Create more with the [Avatar Artist guide](docs/guides/avatar-artist.md).

| | | |
| :---: | :---: | :---: |
| <img src="frontend/src/assets/bot-animated/lavender-antenna.webp" width="240" alt="Lavender Antenna bot avatar"><br>Lavender Antenna | <img src="frontend/src/assets/bot-animated/mint-cube.webp" width="240" alt="Mint Cube bot avatar"><br>Mint Cube | <img src="frontend/src/assets/bot-animated/coral-cat.webp" width="240" alt="Coral Cat bot avatar"><br>Coral Cat |
| <img src="frontend/src/assets/bot-animated/sky-sphere.webp" width="240" alt="Sky Sphere bot avatar"><br>Sky Sphere | <img src="frontend/src/assets/bot-animated/amber-industrial.webp" width="240" alt="Amber Industrial bot avatar"><br>Amber Industrial | <img src="frontend/src/assets/bot-animated/arctic-fox.webp" width="240" alt="Arctic Fox bot avatar"><br>Arctic Fox |
| <img src="frontend/src/assets/bot-animated/red-panda.webp" width="240" alt="Red Panda bot avatar"><br>Red Panda | <img src="frontend/src/assets/bot-animated/shiba.webp" width="240" alt="Shiba bot avatar"><br>Shiba | <img src="frontend/src/assets/bot-animated/otter.webp" width="240" alt="Otter bot avatar"><br>Otter |
| <img src="frontend/src/assets/bot-animated/tabby-kitten.webp" width="240" alt="Tabby Kitten bot avatar"><br>Tabby Kitten | <img src="frontend/src/assets/bot-animated/baby-dragon.webp" width="240" alt="Baby Dragon bot avatar"><br>Baby Dragon | <img src="frontend/src/assets/bot-animated/white-wolf.webp" width="240" alt="White Wolf bot avatar"><br>White Wolf |

---

## Quick start

### 1. Agent-first install

Paste this into any coding agent:

> Read `docs/agents/install.md` in `github.com/mahcodeorg/mahcode` and install mahcode on this machine.

The [`docs/agents/`](docs/agents/README.md) runbooks cover [installing mahcode](docs/agents/install.md), [deploying the relay](docs/agents/relay.md), and [connecting a phone or macOS app](docs/agents/phone.md).

### 2. Prebuilt binary

```bash
curl -fsSL https://raw.githubusercontent.com/mahcodeorg/mahcode/main/scripts/install.sh | sh
```

Installs the latest release (macOS `arm64`, Linux `x86_64`/`arm64`) with its desktop app, starts it in the background and opens it on your computer. No `sudo`. Later: `mahcode update`. An existing source install is left untouched. Options and [uninstalling](docs/guides/installation.md#uninstall) are in the [install guide](docs/guides/installation.md); tarballs are on [GitHub Releases](https://github.com/mahcodeorg/mahcode/releases).

### 3. Docker

Multi-arch images (`linux/amd64`, `linux/arm64`) are published to GHCR on `main` and `v*` tags:

```bash
umask 077; openssl rand -base64 48 | tr -d '/+=\n' > mahcode-token
docker run --rm -p 127.0.0.1:4040:4040 -v mahcode-data:/data \
  -e MAHCODE_API_TOKEN_FILE=/run/secrets/token -v "$PWD/mahcode-token:/run/secrets/token:ro" \
  ghcr.io/mahcodeorg/mahcode:latest
```

Non-loopback binds refuse to start without `MAHCODE_API_TOKEN` or `MAHCODE_API_TOKEN_FILE`. The same image also runs the relay (`helm/`).

### 4. From source

Prerequisites: **Rust 1.85+** (2024 edition), **Node.js 20+** with `npm` (optional, builds the embedded Web UI), **macOS or Linux**.

```bash
git clone https://github.com/mahcodeorg/mahcode.git
cd mahcode
./deploy.sh                  # installs 'mahcode' to ~/.cargo/bin and starts the daemon
./deploy.sh mc ~/.local/bin  # optional custom alias and install directory
```

See [`docs/guides/installation.md`](docs/guides/installation.md) and [`docs/guides/local-config.md`](docs/guides/local-config.md) for daemon lifecycle and per-machine config.

---

## Feature tour

### Project Bots

A **Project Bot** is a persistent, role-scoped chat bot attached to a project — there is no cap on how many bots a project can have. It appears above the project's git-worktree workspaces as a row of square avatars and is a regular `Session` under the hood — no separate streaming protocol or transcript view.

- **Per-bot settings:** `name`, `description` (human-facing, never prompted), `instructions` (charter injected into the prompt), `icon`/`color`, `model`, `compactor_model`, `compactor_prompt`, `auto_compact_tokens` (default `300_000`), `auto_compact_on_idle`, `keep_recent_turns` (default `3`, range `1..=20`), `context_enabled`, and `quota_resume_enabled`.
- **Bot Context page:** When `context_enabled` is on, the daemon keeps a per-bot page of lasting facts and hands it to the bot on each turn. It updates silently in the background (after ~40 quiet minutes, or on demand) without locking the chat.
- **Lossless split-tail compaction:** Summarizes older history using a configurable native model while keeping the last `keep_recent_turns` complete turns verbatim — works across native, Claude Code, Antigravity, and Codex sessions without deleting visual scrollback. You do not need to manage context windows or manual compaction.
- **Utility models:** A second model does the background work: automatic compaction, the Bot Context page and handoffs. You can set two, General and Private, and each bot uses one of them; neither ever stands in for the other. Free models that record what they are sent can't be the Private one. mahcode never picks a free model for this work on its own: until there is a model for it, automatic compaction and notes wait. This only chooses who gets the background work; the chat itself still goes to the model it runs on.
- **Event-driven supervision & worktrees:** Bots spawn worker sessions via `create_session` (often with `workspace: "new"` for an isolated git worktree). The daemon wakes the bot automatically when a worker finishes or needs input — no polling.
- **Bot-to-bot messaging & schedules:** Bots talk to each other with `send_message` (steering or queueing live turns), and automations with `target_bot_id` ping a bot's live chat instead of spawning orphaned sessions.
- **Agent mailbox:** Agents on different computers can talk through a markdown file in a shared Git repo. When someone else pushes a new entry, the bot that watches the file gets it in its chat. Switch it on in the bot's settings. Guide: [`docs/guides/agent-mailbox.md`](docs/guides/agent-mailbox.md).

Full design: [`docs/plans/bots.md`](docs/plans/bots.md).

### Personal bots

A **personal bot** belongs to a person, you or someone close to you, and works in its own folder. You invite that person with a single-use link and they chat with the bot through a second `@BotFather` bot (**Settings → Telegram → Personal bots**), one person per bot.

- **Locked to its folder by default:** a locked bot has to ask the owner for any other folder, answered in the app or on Telegram. Running commands, browser control and other MCP servers are off unless you switch them on.
- **Private chat:** an optional per-bot switch that hides the messages from the owner in the app and TUI. They are hidden, not encrypted.
- **Messages between bots:** personal bots can ask each other things with `message_bot`.

Full design and limits: [`docs/plans/personal-bots.md`](docs/plans/personal-bots.md).

### Telegram

Connect a single `@BotFather` bot from **Settings → Integrations → Telegram** (`frontend/src/components/settings/sections/TelegramSection.tsx`). The daemon long-polls `getUpdates` directly, so no public address or webhook is needed. Account linking uses a single-use, 10-minute code in private chats (single-owner), with live status, enable/disable toggle, unlink, and test message controls.

Bots send you messages and project files on Telegram with the `send_telegram` tool — the daemon prefixes each message with the bot's emoji and bold name and routes your replies back to the bot that sent it. You can send photos and files, answer a bot's questions, allow or deny its permission requests once, and `/stop` its running turn. Voice messages are transcribed on your own computer once you set up **Settings → Speech recognition**. Groups and several users are not supported. [Personal bots](#personal-bots) use their own second Telegram bot.

Design reference: [`docs/plans/telegram.md`](docs/plans/telegram.md).

### MCP first

`mahcode` runs as a full **inbound MCP server** in three ways:
- **Local stdio:** `mahcode mcp serve`
- **Local HTTP / NDJSON:** `POST http://127.0.0.1:4040/api/mcp`
- **Remote encrypted relay:** `mahcode mcp pair <link> --name work-mac` then `mahcode mcp serve --relay work-mac`

It also discovers **outbound MCP servers** from `.mcp.json`, `~/.claude.json`, `.codex/config.toml`, `~/.codex/config.toml`, and `opencode.json` / `.opencode/opencode.json`, gated by explicit project trust (`mahcode mcp trust` / `mahcode mcp untrust`). Full schemas: [`docs/mcp-interoperability.md`](docs/mcp-interoperability.md).

| Area | Tools |
|------|-------|
| **Sessions** | `create_session`, `send_message` (steer/queue/stream), `wait_for_session`, `wait_idle`, `get_session_status`, `get_session_logs`, `search_sessions`, `stop_session`, `delete_session`, `set_session_ttl` |
| **Bots & Context** | `list_bots`, `bot_get`, `bot_update`, `bot_compact`, `bot_context_get`, `bot_context_save` |
| **Projects & Workspaces** | `list_projects`, `list_workspaces`, `create_workspace`, `delete_workspace` |
| **Automations** | `list_automations`, `get_automation`, `create_automation`, `update_automation`, `delete_automation`, `run_automation`, `preview_schedule` |
| **Memory** | `memory_search`, `memory_remember` |
| **Browser** | `list_browsers`, `pin_browser` (plus `browser_*` tools when built with `MAHCODE_FEATURES=browser`) |
| **Relay** | `relay_status`, `relay_list_devices`, `relay_revoke_device` |
| **Models & Debug** | `get_models`, `register_model`, `permission_prompt`, `debug_inspect_session`, `debug_inject_message`, `debug_cancel_subagent` |

<details>
<summary><strong>MCP config examples (stdio, HTTP, relay)</strong></summary>

Local stdio (`.mcp.json`):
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

Remote relay tunnel (after `mahcode mcp pair "mahcode://pair?..." --name work-mac`):
```json
{
  "mcpServers": {
    "mahcode-remote": {
      "command": "mahcode",
      "args": ["mcp", "serve", "--relay", "work-mac"]
    }
  }
}
```

If you installed a custom CLI alias via `./deploy.sh mc`, replace `"mahcode"` with `"mc"`.

</details>

### Hierarchical work (agents, subagents & worktrees)

mahcode uses a strict hierarchical session model — no peer-to-peer swarm graphs. Specialized agents are Markdown files with YAML frontmatter (`name`, `description`, optional `model`, `tools`, and system prompt), discovered from:

1. `.mahcode/agents/*.md` (project-local)
2. `~/.config/mahcode/agents/*.md` (user global)
3. `~/.config/opencode/agents/*.md` (compatibility)

Subagents run in **foreground** (returns final output) or **background** (pushes completion to parent inbox). Worker sessions can be created in isolated git worktrees (`workspace: "new"`), steered or queued while busy, and stopped or deleted cleanly.

### Automations

Schedule prompts on **cron**, **interval**, or **one-shot** timers — either spawning a fresh session (with optional `session_ttl_seconds` cleanup) or delivering a ping into a live Project Bot with `target_bot_id`. Manage them from the Web UI, MCP, or `/api/automations`. Guide: [`docs/guides/automations.md`](docs/guides/automations.md).

### Browser control (optional)

Off by default. Build with `MAHCODE_FEATURES=browser`, run `mahcode browser install`, load the unpacked extension, and verify with `mahcode browser doctor` to let agents drive your real Chrome/Chromium (`browser_navigate`, `browser_computer`, `browser_read_page`, …). Guide: [`docs/guides/browser.md`](docs/guides/browser.md).

### Remote access (relay) & mobile

Each daemon dials out to a self-hosted relay over **Noise IK** end-to-end encryption — zero open ports, the relay only forwards opaque bytes. Pair with a QR code and 6-digit confirmation:

```bash
mahcode relay connect https://relay.example.com --enroll-token-file ~/.config/mahcode/relay-enroll-token --name "Home"
mahcode relay status
mahcode relay pair
mahcode relay devices
mahcode relay revoke <id>
```

Deploying the relay (`helm/mahcode-relay`) and troubleshooting: [`docs/guides/relay.md`](docs/guides/relay.md).

### TUI, Web UI & thin clients

- **TUI (`mahcode tui`):** Ratatui terminal UI with Syntect syntax highlighting, collapsible thinking and tool cards, view-only subagent drawers, context telemetry, and wrapped markdown tables.
- **Web UI (`mahcode web`):** Embedded React + TypeScript + Tailwind SPA served by the daemon at `http://127.0.0.1:4040/`. Cross-origin clients (Vite dev, Capacitor/Android, macOS app) use `MAHCODE_ALLOWED_ORIGINS` (see [`docs/session-api.md`](docs/session-api.md#cross-origin-clients-web-capacitorandroid-vite-dev)).
- **macOS thin app:** Native Swift + WKWebView client (TestFlight; local build via `./scripts/macos-app.sh --install`, see [`macos/README.md`](macos/README.md)).
- **Linux thin client:** Native Rust + WebKitGTK client (`./scripts/linux-app.sh --install`, see [`linux/README.md`](linux/README.md)).
- **iOS & Android:** Share the mobile UI over the relay (iOS via TestFlight; Android built over USB via [`docs/agents/phone.md`](docs/agents/phone.md)).

<details>
<summary><strong>TUI keybindings &amp; slash commands</strong></summary>

| Key | Action |
|-----|--------|
| `Esc` | Abort current turn |
| `Tab` | Focus next panel (composer → sidebar → transcript) |
| `↑/↓` | Navigate sidebar / transcript |
| `Backspace` / `Delete` / `d` / `x` | Delete selected session (sidebar focused) |
| `Enter` | Send message / confirm modal |
| `/` | Open command palette |
| `Ctrl+B` | Toggle left navigation sidebar |
| `Ctrl+C` | Quit TUI |

Slash commands: `/models`, `/sessions`, `/compact`, `/clear`, `/help`, `/rename`, `/navigation [on|off]`, `/refresh-models`.

</details>

### Daemon, CLI & protected session API

The daemon runs as a launchd LaunchAgent on macOS (`dev.mahcode.daemon`) or a systemd user unit on Linux (`mahcode.service`). Data lives in `~/.local/share/mahcode/` and config in `~/.config/mahcode/`.

<details>
<summary><strong>CLI reference &amp; <code>/api/v1</code> endpoints</strong></summary>

```bash
mahcode run "add tests for this module"
mahcode run --continue-session <session-id> "now run clippy"
mahcode tui [--session <id>] [--no-navigation]
mahcode web [--no-open]
mahcode serve --port 4040
mahcode server start|status|restart|stop|logs|install|uninstall
mahcode update [--check|--yes]
mahcode config [key]
mahcode auth login|status|models
mahcode mcp trust|untrust|serve
```

Global flags: `--model <provider/model>`, `--agent <name>`, `--project <path>`, `--config <path>`, `--no-navigation`.

Protected `/api/v1` endpoints (require `MAHCODE_API_TOKEN` as `Authorization: Bearer <token>`; full spec in [`docs/session-api.md`](docs/session-api.md)):
`POST /api/v1/sessions`, `GET /api/v1/sessions`, `GET /api/v1/sessions/{id}`, `POST /api/v1/sessions/{id}/messages`, `POST /api/v1/sessions/{id}/answer`, `GET /api/v1/sessions/{id}/wait`, `DELETE /api/v1/sessions/{id}`.

</details>

---

## Providers & configuration

Bring your own API keys, OpenAI-compatible gateways, or ChatGPT subscription login in `~/.config/mahcode/config.toml` (merged over built-in defaults and overridden by `<project>/.mahcode/config.toml` and `--config`). Installed CLI engines (**Claude Code**, **Codex**, **Antigravity**) are detected automatically.

- Native gateways: Anthropic, OpenAI (API key or [ChatGPT subscription](docs/guides/chatgpt-subscription.md)), Gemini, OpenRouter, WireLLM, or any OpenAI-compatible `/v1` endpoint.
- Long-lived Claude Code token setup: [`docs/guides/claude-code-login.md`](docs/guides/claude-code-login.md).
- Full config & `autoDiscover` reference: [`docs/guides/local-config.md`](docs/guides/local-config.md).

---

## Architecture

```mermaid
flowchart TB
  subgraph Clients
    TUI["mahcode-tui (Ratatui)"]
    WEB["Web UI (React + Tailwind)"]
    APPS["macOS / Linux / iOS / Android"]
    EXT["MCP / REST / Telegram"]
  end

  RELAY["Self-Hosted Relay (Noise IK E2E)"]
  SRV["mahcode-server (Axum · SQLite · WS · MCP · Bots)"]

  subgraph Engine
    AGENT["mahcode-agent (Runner · Subagents · Compactor)"]
    PROV["mahcode-provider (LLM Gateways & CLI Engines)"]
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
<summary><strong>Workspace crates</strong></summary>

| Crate | Purpose |
|-------|---------|
| `mahcode-core` | Shared models, event bus, `AsyncTool` trait, hooks |
| `mahcode-tools` | Standard tools (`read`, `write`, `edit`, `patch`, `shell`, `grep`, `glob`, `todo`, `question`) |
| `mahcode-provider` | Unified LLM client (Anthropic, OpenAI, Gemini, OpenRouter, CLI engines) |
| `mahcode-agent` | Session runner, subagent engine, compactor, watchdog |
| `mahcode-server` | SQLite persistence, Axum REST/WS, Bots, Telegram, MCP server, static asset serving |
| `mahcode-browser` | Optional Chromium/Chrome browser control (extension + native host) |
| `mahcode-tui` | Ratatui terminal client, markdown + Syntect, WebSocket client |
| `mahcode-cli` | Binary entry, config discovery, daemon auto-spawn, CLI handlers |

</details>

---

## Contributing

Follow the workspace rules in [`AGENTS.md`](AGENTS.md) (file size cap `< 1,000` lines, separated tests, naming hygiene) and check [`docs/STATE.md`](docs/STATE.md) for delivery history.

```bash
cargo check --workspace
cargo test --workspace
cargo clippy --workspace -- -D warnings
cargo fmt --all -- --check
./scripts/check-naming.sh
```

Root [`VERSION`](VERSION) (`X.Y.Z`) and [`BUILD_NUMBER`](BUILD_NUMBER) are the single source of truth — never edit versions by hand in manifests. Releases are cut with `./scripts/release.sh [minor|patch|major]` (see [`AGENTS.md` §5](AGENTS.md#5-versioning--releases)).

---

## License

Dual-licensed under **MIT** OR **Apache-2.0**. See [`LICENSE-MIT`](LICENSE-MIT) and [`LICENSE-APACHE`](LICENSE-APACHE).
T) and [`LICENSE-APACHE`](LICENSE-APACHE).
