export const HERO_CONTENT = {
  eyebrow: 'ONE HARNESS · RUST 2024',
  headline: 'One harness that connects every coding agent.',
  lede: 'Run Claude Code, Codex CLI, and Antigravity inside the same session model—shared tool cards, live subagent trees, scheduled automations, an MCP-first API, and Noise-encrypted mobile clients.',
  primaryCta: { label: 'Install mahcode', href: '#install' },
  secondaryCta: { label: 'How it works', href: '#engines' },
};

export const ENGINES_SECTION = {
  eyebrow: 'UNIFIED SESSIONS',
  title: 'Switch engines mid-conversation without losing your thread.',
  body: 'Claude Code, Codex CLI, and Antigravity run natively under one daemon. Their tool calls render as identical diff and shell cards, their subagents appear as live child sessions, and you can migrate context between engines on the fly.',
  points: [
    'Same session tree, tool cards, and workspace locks across claude, codex, and agy',
    'Carry conversation history as-is or summarize into the next engine with /handoff',
    'Per-engine quota meters and context-window tracking built into the session header',
  ],
};

export const AUTOMATIONS_SECTION = {
  eyebrow: 'AUTOMATIONS & MCP-FIRST',
  title: 'Scheduled runs as real sessions. An API built for other agents.',
  body: 'Schedule cron, interval, or one-shot prompts that launch full sessions in your projects—or drive mahcode directly from another agent over stdio or HTTP MCP.',
  points: [
    'Automations run with full tools, subagents, overlap control, and auto-cleanup TTLs',
    'Native Rust harness: read, edit, patch, grep, glob, persistent shell, and parent→child subagents',
    'First-class JSON-RPC 2.0 MCP server (mc mcp serve) for creating, steering, and waiting on sessions',
  ],
  mcpSnippetLabel: '.mcp.json · control mahcode from any agent',
  mcpSnippet: `{
  "mcpServers": {
    "mahcode": {
      "command": "mc",
      "args": ["mcp", "serve"]
    }
  }
}`,
};

export const MOBILE_SECTION = {
  eyebrow: 'MOBILE & NOISE IK RELAY',
  title: 'Every machine in your pocket. Zero open ports at home.',
  body: 'Pair your iPhone, Android phone, browser, or macOS app with your home or work daemon through a tiny relay you host yourself (0.1 CPU / 64 MB).',
  points: [
    'End-to-end encrypted with Noise IK_25519_ChaChaPoly_BLAKE2s—the relay sees only opaque bytes',
    'Daemon dials out over WSS; works behind NAT with no port forwarding or VPN',
    'QR + 6-digit verification pairing and instant per-device revocation (mc relay revoke)',
  ],
};

export const SURFACES_SECTION = {
  eyebrow: 'EVERY SURFACE · ONE BINARY',
  title: 'Built in Rust. Ready to run.',
  surfaces: [
    {
      tag: 'mahcode-tui',
      title: 'Ratatui TUI',
      desc: 'Syntect code highlighting, collapsible thinking drawer, streaming tool cards, and subagent inspection.',
    },
    {
      tag: 'Web & macOS',
      title: 'Embedded UI + Thin App',
      desc: 'React Web UI compiled into the daemon binary, plus a ~1.2 MB Keychain-backed macOS app.',
    },
    {
      tag: '--features browser',
      title: 'Browser Control',
      desc: 'Optional native-messaging Chromium CDP integration with per-session browser pinning.',
    },
    {
      tag: 'Hardened Daemon',
      title: 'Security by Default',
      desc: 'Constant-time bearer auth, 401 rate-limiting, CSP headers, and secret-scrubbed tool subprocesses.',
    },
  ],
};

export const INSTALL_STEPS = [
  {
    label: '1. Clone and deploy',
    status: 'Release build',
    command: `git clone https://github.com/nchanged/mahcode.git
cd mahcode
./deploy.sh mc          # builds release binary, installs ~/.cargo/bin/mahcode + mc alias`,
  },
  {
    label: '2. Launch TUI or Web UI',
    status: 'Auto-starts daemon',
    command: `mc                      # interactive Ratatui TUI
mc web                  # embedded Web UI at http://127.0.0.1:4040/`,
  },
  {
    label: '3. Manage background service',
    status: 'launchd / systemd',
    command: `mc server status        # pid, uptime, binary path, /api/health
mc server logs -f       # follow daemon logs
mc server restart       # reload after config or binary updates`,
  },
];
