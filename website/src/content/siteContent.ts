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
    'Native Rust Agent',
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
  eyebrow: '01 · BRING YOUR OWN ENGINE & KEYS',
  title: 'Every engine in one session model.',
  body: 'Plug in the CLI subscriptions and API keys you already pay for—all inside one unified session model. No token markup, no locked-in thread history.',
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
      id: 'direct',
      name: 'Anthropic · OpenAI · Gemini',
      auth: 'API keys in config.toml',
      detail: 'Direct streaming, thinking mode, and native tool calling.',
      badge: 'Native Rust',
    },
    {
      id: 'gateways',
      name: 'OpenRouter & Gateways',
      auth: 'autoDiscover = true',
      detail: 'Connect OpenRouter, WireLLM, or any OpenAI-compatible /v1 endpoint.',
      badge: 'OpenAI-compat',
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
  eyebrow: '03 · CODING WORKFLOW & AUTOMATIONS',
  title: 'Steer live turns. Isolate worktrees. Automate on schedule.',
  body: 'Direct control over running turns, branch isolation, child sessions, and recurring tasks—across both the TUI and GUI.',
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
  automations: {
    eyebrow: 'Scheduled Sessions & Browser Control',
    title: 'Run recurring tasks and drive real Chrome tabs.',
    body: 'Schedule cron, interval (>=300s), or one-shot sessions inside any repository with optional TTL auto-cleanup. Need browser verification? Enable --features browser to pin sessions to your real signed-in Chrome.',
    points: [
      'Manage schedules from the GUI, REST API, or MCP create_automation',
      'Optional inactivity ttl_seconds automatically cleans up ephemeral runs',
      'Per-session Chrome pinning (--features browser) with domain rules',
    ],
  },
};

export interface McpToolSpec {
  name: string;
  summary: string;
}

export const MCP_SECTION = {
  eyebrow: '02 · MCP AS A FIRST-CLASS CITIZEN',
  title: 'Create sessions externally. Wait for completion. Monitor live.',
  body: 'Expose the daemon as a full MCP server over stdio, HTTP (with live token streaming), or your Noise IK relay. Any external agent, CI job, or script can spin up sessions, steer running turns, wait event-driven until completion, and inspect logs.',
  points: [
    'Create & steer sessions from outside: create_session (with TTL & browser pin) and send_message',
    'Zero-polling completion waits: wait_for_session / wait_idle blocks server-side up to 600s until idle, failed, or a user question',
    'Live monitoring & search: get_session_status, search_sessions, and paginated get_session_logs with fuzzy filtering',
    'Outbound MCP discovery: loads .mcp.json, ~/.claude.json, .codex/config.toml & opencode.json gated by mahcode mcp trust',
  ],
  tools: [
    {
      name: 'create_session',
      summary: 'Create an isolated session in any directory with optional model, agent profile, ttl_seconds, and browser pin.',
    },
    {
      name: 'send_message',
      summary: 'Start a turn, steer a running turn, queue a follow-up, or stream tokens (stream: true) over stdio/HTTP.',
    },
    {
      name: 'wait_for_session',
      summary: 'Block server-side until the session becomes idle, fails, or asks a question—zero polling required.',
    },
    {
      name: 'get_session_status',
      summary: 'One-shot snapshot of session status, active child subagents, and latest assistant result.',
    },
    {
      name: 'get_session_logs',
      summary: 'Read paginated transcripts with fuzzy query search and around_index context windows.',
    },
    {
      name: 'search_sessions',
      summary: 'Filter sessions by directory, status, parent/subagent hierarchy, or fuzzy query.',
    },
    {
      name: 'create_automation',
      summary: 'Schedule recurring cron, interval, or one-shot sessions in a project.',
    },
    {
      name: 'pin_browser',
      summary: 'Pin a session to a specific connected Chrome instance by PID or profile directory.',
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
      value: '1 binary',
      label: 'Daemon, TUI, Web UI, MCP server, and Noise IK relay in one executable',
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
