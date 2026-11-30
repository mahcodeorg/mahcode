export const HERO_CONTENT = {
  eyebrow: 'Pure Rust 2024 · v1.1.0 · MIT / Apache-2.0',
  headlineLines: ['One Rust daemon.', 'Every coding agent.'],
  lede: 'Run Claude Code, Codex, Antigravity, and native Rust sessions from a single daemon under 20 MB—across TUI, Web, macOS, iOS, and Android, with zero open ports.',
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
  eyebrow: '02 · CODING WORKFLOW',
  title: 'Steer live turns. Isolate worktrees. Run subagents.',
  body: 'Direct control over running turns, branch isolation, and child sessions—across both the TUI and GUI.',
  pillars: [
    {
      eyebrow: 'Live Turn Control',
      title: 'Steer mid-flight instead of aborting',
      body: 'Send a correction while the agent is still working. Steer injects at the next safe step boundary; Queue holds the follow-up until idle.',
      highlights: [
        'Works from TUI, GUI, phone, and MCP send_message',
        'Steers never drop silently if a turn finishes first',
        'Live token & quota meters in every session header',
      ],
      codeTag: 'mode: "steer" | "queue"',
    },
    {
      eyebrow: 'Branch Isolation',
      title: 'Per-session git worktrees built in',
      body: 'Spin up an isolated git worktree or switch branches per session directly in the workspace—parallel agents never collide on your working tree.',
      highlights: [
        'Dedicated working directory per session worktree',
        'Inspect dirty status, branches, and checkout state',
        'Unified diff & shell cards across every engine',
      ],
      codeTag: 'POST /api/sessions/{id}/git/worktree',
    },
    {
      eyebrow: 'Subagents',
      title: 'Isolated child sessions & Markdown profiles',
      body: 'Define reusable agents in .mahcode/agents/*.md with model overrides and tool allowlists. Delegate tasks in the foreground or background.',
      highlights: [
        'Background subagents deliver results back to the parent automatically',
        'View-only drawers keep child logs out of the main transcript',
        'Reads .mahcode/agents, ~/.config/mahcode/agents & ~/.config/opencode/agents',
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
    'Cron, interval (>=300s), and one-shot automations with optional session TTL cleanup',
    'Optional Chrome control (--features browser): your signed-in tabs + per-session browser pinning',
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
  subtitle: 'Pure Rust · MIT OR Apache-2.0',
  stats: [
    {
      value: '< 20 MB',
      label: 'mahcode daemon RSS on macOS with live sessions (~18 MB measured)',
    },
    {
      value: '~1.2 MB',
      label: 'Native macOS app bundle (zero Electron or bundled Chromium)',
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
    'Clean modular Rust workspace—easy to audit, customize, and fork',
  ],
};

export const SURFACES_SECTION = {
  eyebrow: '06 · TUI, GUI & INSTALL',
  title: 'Every surface. Running in 60 seconds.',
  surfaces: [
    {
      tag: 'TUI',
      title: 'Terminal UI',
      desc: 'Syntax-highlighted diffs, collapsible thinking drawer, streaming tool cards, and subagent inspection.',
    },
    {
      tag: 'GUI · Web & macOS',
      title: 'Web UI + ~1.2 MB Mac App',
      desc: 'Built-in Web UI served directly by the daemon, plus a native Keychain-backed macOS app.',
    },
    {
      tag: 'iOS & Android',
      title: 'Mobile Clients',
      desc: 'Keychain / Keystore-backed native apps pairing over QR code to your self-hosted Noise IK relay.',
    },
    {
      tag: '--features browser',
      title: 'Optional Chrome Control',
      desc: 'Let agents use your real Chrome tabs and sign-ins with per-session pinning and domain rules.',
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
mahcode              # launches TUI & auto-starts daemon
mahcode web          # opens Web UI at 127.0.0.1:4040`,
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
