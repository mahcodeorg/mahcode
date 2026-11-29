export const HERO_CONTENT = {
  eyebrow: 'Pure Rust 2024 · v1.1.0 · MIT / Apache-2.0',
  headlineLines: ['One Rust daemon.', 'Every coding agent.'],
  lede: 'Run Claude Code, Codex, Antigravity, and native Rust sessions from a single daemon under 20 MB—across Ratatui TUI, Web UI, macOS, iOS, and Android, with zero open ports.',
  primaryCta: { label: 'Install mahcode', to: '/install' },
  secondaryCta: { label: 'All downloads', to: '/download' },
  repoCta: { label: 'View source on GitHub' },
  enginesStrip: [
    'Claude Code',
    'Codex CLI',
    'Antigravity',
    'Kilo Free (0 keys)',
    'Anthropic · OpenAI · Gemini',
    'Inbound & Outbound MCP',
  ],
};

export interface EngineGridItem {
  id: string;
  name: string;
  auth: string;
  detail: string;
  badge: string;
}

export const ENGINES_SECTION = {
  eyebrow: '01 · BRING YOUR OWN SUBSCRIPTION — OR ZERO KEYS',
  title: 'Every engine in one session model.',
  body: 'Plug in the CLI subscriptions and API keys you already pay for, or start immediately with the built-in keyless Kilo gateway. No token markup, no locked-in thread history.',
  engines: [
    {
      id: 'claude',
      name: 'Claude Code',
      auth: 'claude auth login',
      detail: 'Auto-discovered when installed; subagents stream as child sessions.',
      badge: 'CLI Engine',
    },
    {
      id: 'codex',
      name: 'Codex CLI & ChatGPT',
      auth: 'codex login · mc auth login',
      detail: 'Use Codex CLI or sign in directly with your ChatGPT subscription.',
      badge: 'CLI + OAuth',
    },
    {
      id: 'antigravity',
      name: 'Antigravity',
      auth: 'Google sign-in',
      detail: 'Native turn tracking, subagent wake handling, and quota telemetry.',
      badge: 'CLI Engine',
    },
    {
      id: 'kilo',
      name: 'Kilo Built-in',
      auth: 'Zero API keys',
      detail: 'Default keyless NVIDIA Nemotron 3 Ultra (1M ctx) & 3.5 Lightning.',
      badge: 'Works OOTB',
    },
    {
      id: 'direct',
      name: 'Direct APIs & Gateways',
      auth: '~/.config/mahcode/config.toml',
      detail: 'Anthropic, OpenAI, Gemini, OpenRouter, WireLLM & autoDiscover.',
      badge: 'Native Rust',
    },
    {
      id: 'handoff',
      name: 'Switch Mid-Thread',
      auth: 'Carry history or /handoff',
      detail: 'Move an active session to another engine without losing context.',
      badge: 'Same Session ID',
    },
  ] satisfies EngineGridItem[],
};

export interface WorkflowPillar {
  eyebrow: string;
  title: string;
  body: string;
  highlights: string[];
  codeTag: string;
}

export const WORKFLOW_SECTION = {
  eyebrow: '02 · CODING WORKFLOW MECHANICS',
  title: 'Steer live turns. Isolate worktrees. Delegate without swarms.',
  body: 'Most wrappers only stream chat. mahcode gives you direct control over running turns, branch isolation, and structured child sessions.',
  pillars: [
    {
      eyebrow: 'Live Turn Control',
      title: 'Steer mid-flight instead of aborting',
      body: 'Send a correction while the agent is still editing or running tests. Steer injects at the next safe step boundary; Queue holds the follow-up until idle.',
      highlights: [
        'Works from TUI, Web/macOS UI, phone, and MCP send_message',
        'Atomic persistence + runner ack so steers never vanish on abort',
        'Live token & per-engine quota meters in every session header',
      ],
      codeTag: 'mode: "steer" | "queue"',
    },
    {
      eyebrow: 'Branch Isolation',
      title: 'Per-session git worktrees built in',
      body: 'Spin up an isolated git worktree or check out a branch per session directly from the server API or workspace UI—parallel agents never step on your working tree.',
      highlights: [
        'Session working_dir override isolated under mahcode worktrees',
        'Inspect dirty status, branches, and checkout state per session',
        'Every edit and shell command renders as uniform diff & terminal cards',
      ],
      codeTag: 'POST /api/sessions/{id}/git/worktree',
    },
    {
      eyebrow: 'Hierarchical Subagents',
      title: 'Markdown agent profiles, zero swarm chaos',
      body: 'Define agents in .mahcode/agents/*.md with YAML frontmatter, model overrides, and strict tool allowlists. No peer-to-peer gossip graphs.',
      highlights: [
        'Foreground (blocking) or background (auto-delivers to parent inbox)',
        'View-only child drawers keep subagent logs out of main transcript',
        'Reads .mahcode/agents, ~/.config/mahcode/agents, and ~/.config/opencode/agents',
      ],
      codeTag: 'tools: ["read", "grep", "shell"]',
    },
  ] satisfies WorkflowPillar[],
};

export interface McpToolSpec {
  name: string;
  summary: string;
}

export const MCP_SECTION = {
  eyebrow: '03 · ONE MCP CONTROL PLANE & SCHEDULER',
  title: 'Script sessions, cron jobs, and Chrome over one protocol.',
  body: 'Expose the daemon over stdio, HTTP (with opt-in NDJSON streaming), or remotely through your Noise IK relay. External agents can drive mahcode, and mahcode discovers your project MCP configs with explicit trust.',
  points: [
    'Discover .mcp.json, ~/.claude.json, .codex/config.toml & opencode.json with mahcode mcp trust',
    'DST-aware cron, interval (>=300s), and one-shot automations with inactivity TTL cleanup',
    'Optional real-Chrome control (--features browser): your signed-in tabs + per-session browser pinning',
  ],
  tools: [
    {
      name: 'create_session',
      summary: 'Start an isolated session in a directory with optional model, agent profile, TTL, and browser pin.',
    },
    {
      name: 'send_message',
      summary: 'Steer a running turn, queue a follow-up, or stream tokens (stream: true) over HTTP/stdio.',
    },
    {
      name: 'wait_for_session',
      summary: 'Event-driven server-side wait until idle, failed, or waiting on a structured user question.',
    },
    {
      name: 'get_session_logs',
      summary: 'Paginated transcript search with fuzzy query and around_index context windows.',
    },
    {
      name: 'create_automation',
      summary: 'Schedule cron, interval, or one-shot prompts with overlap/catch-up rules and session TTLs.',
    },
    {
      name: 'pin_browser',
      summary: 'Lock a session to a specific connected Chrome instance by PID or profile directory.',
    },
  ] satisfies McpToolSpec[],
  snippets: [
    {
      id: 'stdio',
      label: 'Local stdio (.mcp.json)',
      status: 'JSON-RPC 2.0',
      code: `{
  "mcpServers": {
    "mahcode": {
      "command": "mc",
      "args": ["mcp", "serve"]
    }
  }
}`,
    },
    {
      id: 'relay',
      label: 'Remote over Noise IK relay',
      status: 'E2E Encrypted',
      code: `{
  "mcpServers": {
    "mahcode-remote": {
      "command": "mc",
      "args": ["mcp", "serve", "--relay", "work-mac"]
    }
  }
}`,
    },
    {
      id: 'http',
      label: 'HTTP + NDJSON streaming',
      status: 'POST /api/mcp',
      code: `curl -X POST http://127.0.0.1:4040/api/mcp \\
  -H "Authorization: Bearer $MAHCODE_API_TOKEN" \\
  -H "Accept: application/json, application/x-ndjson" \\
  -d '{"jsonrpc":"2.0","id":1,"method":"tools/list"}'`,
    },
  ],
};

export const CONNECTED_SECTION = {
  eyebrow: '04 · REMOTE ACCESS WITHOUT OPEN PORTS',
  title: 'Your PC daemon, in your pocket—through your own relay.',
  body: 'Reach your home MacBook, Linux workstation, or cloud pod from iPhone, Android, macOS, or a remote MCP client without port-forwarding, Tailscale, or VPNs.',
  points: [
    'Noise IK end-to-end encryption (Noise_IK_25519_ChaChaPoly_BLAKE2s): the relay forwards only opaque bytes',
    'Daemon dials out over WSS behind NAT—nothing listens publicly on your machine',
    'QR + 6-digit verification pairing and instant per-device revocation',
  ],
  commands: [
    { step: '1. Enroll daemon', cmd: 'mc relay connect https://relay.example.com --name "Work Mac"' },
    { step: '2. Pair device', cmd: 'mc relay pair   # scan QR, confirm 6-digit code' },
    { step: '3. Revoke anytime', cmd: 'mc relay revoke <device-id>' },
  ],
};

export const FOOTPRINT_SECTION = {
  eyebrow: '05 · MEASURED ARCHITECTURE',
  title: 'No Electron. Measured in megabytes.',
  subtitle: 'Pure Rust 2024 · 8 focused crates · MIT OR Apache-2.0',
  stats: [
    {
      value: '< 20 MB',
      label: 'mahcode daemon RSS on macOS with live sessions (~18 MB measured)',
    },
    {
      value: '~1.2 MB',
      label: 'Native Swift + WKWebView macOS thin client (156 KB binary + embedded UI)',
    },
    {
      value: '~3 MiB',
      label: 'Self-hosted Noise IK relay pod running in Kubernetes',
    },
    {
      value: '0 keys',
      label: 'Required to start—built-in Kilo Nemotron 3 Ultra (1M ctx) works out of the box',
    },
  ],
  securityPoints: [
    'Loopback-only (127.0.0.1:4040) by default; refuses non-loopback bind without MAHCODE_API_TOKEN',
    'Constant-time bearer auth, 401 rate-limiting, CSP headers, and secret-scrubbed tool subprocesses',
    'Single 8-crate Rust workspace with every .rs file capped under 1,000 lines—easy to audit and fork',
  ],
};

export const SURFACES_SECTION = {
  eyebrow: '06 · EVERY SURFACE & INSTALL',
  title: 'Forkable Rust architecture. Running in 60 seconds.',
  surfaces: [
    {
      tag: 'mahcode-tui',
      title: 'Ratatui Terminal UI',
      desc: 'Syntect syntax highlighting, collapsible thinking drawer, streaming diff/shell cards, and subagent inspection.',
    },
    {
      tag: 'Web & macOS',
      title: 'Embedded UI + ~1.2 MB Mac App',
      desc: 'React + Tailwind SPA compiled into the Rust binary, plus a native Keychain-backed macOS thin client.',
    },
    {
      tag: 'iOS & Android',
      title: 'Mobile Clients',
      desc: 'Keychain / Keystore-backed native apps pairing over QR code to your self-hosted Noise IK relay.',
    },
    {
      tag: '--features browser',
      title: 'Optional Chrome Control',
      desc: 'Native-messaging Chromium extension with per-session pinning, real tabs/logins, and domain policies.',
    },
  ],
};

export const INSTALL_TABS = [
  {
    id: 'one-liner',
    tabLabel: 'Prebuilt binary',
    frameLabel: 'macOS arm64 · Linux x86_64/arm64',
    status: 'SHA256 verified',
    code: `curl -fsSL https://raw.githubusercontent.com/mahcodeorg/mahcode/main/scripts/install.sh \\
  | sh
mahcode              # launches Ratatui TUI & auto-starts daemon
mahcode web          # opens embedded Web UI at 127.0.0.1:4040`,
  },
  {
    id: 'agent',
    tabLabel: 'Agent-first prompt',
    frameLabel: 'Paste into Claude Code, Codex, or Cursor',
    status: 'Runbook-driven',
    code: `Read docs/agents/install.md in github.com/mahcodeorg/mahcode
and install mahcode on this machine.`,
  },
  {
    id: 'source',
    tabLabel: 'From source / Docker',
    frameLabel: 'Rust 1.85+ · multi-arch GHCR',
    status: 'MIT / Apache-2.0',
    code: `git clone https://github.com/mahcodeorg/mahcode.git && cd mahcode
./deploy.sh mc       # builds release, installs ~/.cargo/bin + mc alias

# Or run the multi-arch container image:
docker pull ghcr.io/mahcodeorg/mahcode:latest`,
  },
];

export const FINAL_CTA = {
  title: 'Keep your subscriptions. Own the daemon.',
  body: 'Free, open source under MIT OR Apache-2.0, and built in Rust without Electron bloat. Start in your terminal, browser, or phone in under a minute.',
};
