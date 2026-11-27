export interface EngineCard {
  name: string;
  cli: string;
  detail: string;
  quotaNote: string;
}

export const EXTERNAL_ENGINES: EngineCard[] = [
  {
    name: 'Claude Code',
    cli: 'claude',
    detail: 'Tool calls stream as native tool cards, inline Agent/Task calls spawn live child sessions, and background Bash runs register in the process drawer.',
    quotaNote: 'Tracks Claude subscription quota meters and surfaces HTTP 429 / stderr diagnostics directly in the session.',
  },
  {
    name: 'Codex CLI',
    cli: 'codex',
    detail: 'Executes under the same session turn lock with deferred steer queuing, collab_tool_call child session mapping, and exit-safe cleanup.',
    quotaNote: 'Captures Codex quota errors and stderr diagnostics on session records.',
  },
  {
    name: 'Antigravity',
    cli: 'agy',
    detail: 'Tails on-disk transcripts for per-step token counts, upgrades truncated edit_file/write_file cards, and tracks invoked subagents plus self-wake deliveries.',
    quotaNote: 'Tracks Antigravity quota meters and normalizes cumulative stream usage into accurate context-window percentages.',
  },
];

export const HANDOFF_EXCERPT = `/handoff              # summarize & migrate into a native mahcode session
/handoff --override   # replace current session history, keep session ID
.mc/handoff.md        # optional per-project prompt + YAML frontmatter`;

export interface HarnessFeature {
  title: string;
  detail: string;
}

export const NATIVE_HARNESS_FEATURES: HarnessFeature[] = [
  {
    title: 'Core tool contracts',
    detail: 'read, write, edit, patch, grep, glob, todo, question, skill, and subagent — strict schemas with line-numbered edits and diff previews.',
  },
  {
    title: 'Background shell & process registry',
    detail: 'Long foreground commands promote to background instead of being killed. Tracked in SQLite across restarts with live log tailing, process_list, process_output, and process_kill.',
  },
  {
    title: 'Hierarchical subagents (no swarms)',
    detail: 'Parent sessions spawn isolated child sessions in foreground (blocking) or background (inbox delivery on completion). View-only child inspection keeps user input on the parent.',
  },
  {
    title: 'Compaction, watchdog, and profiles',
    detail: 'Automatic context compaction with checkpoints, .mc/watchdog.md on-stop rules, Markdown + YAML agent profiles with tools allowlists, and vision-gated image tool results.',
  },
];

export const AGENT_PROFILE_SNIPPET = `---
name: "rust-reviewer"
description: "Independent Rust code reviewer for phase sign-off"
model: "anthropic/claude-sonnet-5-5"
tools: ["read", "write", "edit", "grep", "glob", "shell"]
---
Review changed crates for safety, modular boundaries, and test coverage.`;

export interface ProviderRow {
  provider: string;
  auth: string;
  capabilities: string;
}

export const PROVIDERS: ProviderRow[] = [
  { provider: 'Anthropic', auth: 'API key / *_FILE', capabilities: 'Claude models, thinking blocks, tool use, SSE streaming' },
  { provider: 'OpenAI', auth: 'API key / *_FILE', capabilities: 'GPT & reasoning models, tool calls, reasoning-effort suffixes (-high, #high, :high)' },
  { provider: 'ChatGPT Subscription', auth: 'mahcode auth login', capabilities: 'Loopback OAuth flow (chatgpt/<slug>), owner-only credentials, explicit config opt-in' },
  { provider: 'Google Gemini', auth: 'API key / *_FILE', capabilities: 'Flash Thinking & Pro, function calling, usage metadata' },
  { provider: 'OpenAI-compatible gateways', auth: 'autoDiscover = true', capabilities: 'OpenAI-compatible /v1/models discovery on startup, hourly, or via /refresh-models' },
];

export interface ClientSurface {
  name: string;
  stack: string;
  highlights: string;
}

export const CLIENT_SURFACES: ClientSurface[] = [
  {
    name: 'Ratatui TUI',
    stack: 'mahcode-tui · Rust',
    highlights: 'Syntect syntax highlighting, collapsible thinking drawer, streaming tool cards, subagent drawers, telemetry sidebar, and command palette.',
  },
  {
    name: 'Embedded Web UI',
    stack: 'React + TypeScript · rust-embed',
    highlights: 'Compiled into the daemon binary at /, real-time WebSocket event sync, project PTY terminal overlay, model picker, and automations view.',
  },
  {
    name: 'macOS Thin Client',
    stack: 'Swift + AppKit + WKWebView (~1.2 MB)',
    highlights: 'Apple Silicon (macOS 13+), stores tokens in macOS Keychain (dev.mahcode.app), handles mahcode://pair deep links natively.',
  },
  {
    name: 'iOS & Android Apps',
    stack: 'Capacitor · Keychain / Keystore',
    highlights: 'QR code camera pairing for relay access, tokens stored in iOS Keychain or Android AES-GCM Keystore, zero cloud-account lock-in.',
  },
];

export const RELAY_FACTS: string[] = [
  'Noise_IK_25519_ChaChaPoly_BLAKE2s end-to-end encryption',
  'Relay forwards opaque bytes only; LLM traffic never crosses it',
  'Interactive TTY pairing: QR / mahcode://pair + 6-digit SAS code',
  'Instant per-device revocation: mc relay revoke <id|name-prefix>',
];

export const AUTOMATION_SNIPPET = `# Schedule from chat ("make this run every weekday at 9"), Web UI, MCP, or REST:
curl -s -XPOST localhost:4040/api/automations -H 'content-type: application/json' -d '{
  "name": "CI watch",
  "project_id": "<project-id>",
  "prompt": "Check CI on main and summarize failures.",
  "schedule": { "type": "cron", "expr": "*/30 9-16 * * 1-5", "timezone": "Europe/Helsinki" },
  "session_ttl_seconds": 86400
}'`;

export const BROWSER_SNIPPET = `# Off by default — compile with MAHCODE_FEATURES=browser
mahcode browser install   # registers native host + unpacks extension
mahcode browser doctor    # verifies Chrome/Chromium + extension + PID

# Controls your real tabs in a purple "mahcode <id>" tab group:
# browser_navigate, browser_computer, browser_read_page, browser_find,
# browser_form_input, browser_console, browser_network, pin_browser`;

export const SECURITY_CONTROLS: HarnessFeature[] = [
  {
    title: 'Constant-time bearer auth & throttling',
    detail: 'Non-loopback binds refuse to start without MAHCODE_API_TOKEN. Ten 401 responses in 60s trigger a 5-minute 429 block per client IP (and /64 IPv6 prefix).',
  },
  {
    title: 'WebSocket subprotocol authentication',
    detail: 'Browsers authenticate /api/ws with Sec-WebSocket-Protocol: mahcode.bearer.<token> — query-string tokens are rejected so credentials never land in proxy logs.',
  },
  {
    title: 'Subprocess secret scrubbing & *_FILE',
    detail: 'Shell tools and stdio MCP servers never inherit API keys or MAHCODE_API_TOKEN. Linux daemons support *_FILE secrets, MAHCODE_RUN_AS privilege drop, and PR_SET_DUMPABLE=0.',
  },
  {
    title: 'Per-project MCP trust & browser masking',
    detail: 'Project-local .mcp.json and .codex/config.toml stay blocked until `mahcode mcp trust`. Browser read_page redacts password/card/token fields as [redacted].',
  },
];
