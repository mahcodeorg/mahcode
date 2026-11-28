export const HERO_CONTENT = {
  headlineLines: [
    'One harness.',
    'One MCP.',
    'Everything connected.',
  ],
  lede: 'Run Claude Code, Codex, Antigravity, and mahcode’s native Rust agent in a single Rust daemon that stays under 20 MB of memory—steerable by any agent over MCP, and reachable from your phone through your own Noise IK relay.',
  primaryCta: { label: 'Install mahcode', href: '#install' },
  secondaryCta: { label: 'How it works', href: '#harness' },
};

export const HARNESS_SECTION = {
  eyebrow: '01 · ONE HARNESS',
  title: 'Every coding agent in the same session model.',
  body: 'Claude Code, Codex, Antigravity, and mahcode’s native Rust agent run as sessions inside one harness. Tool calls render as identical diff and shell cards, subagents stream as child sessions, and you can switch engines mid-conversation.',
  points: [
    'Unified session tree, workspace locks, and diff/shell tool cards across all four engines',
    'Switch engine mid-thread: carry conversation history as-is or summarize with /handoff',
    'Built-in context-window tracking and per-engine quota meters in the session header',
  ],
};

export const MCP_SECTION = {
  eyebrow: '02 · ONE MCP',
  title: 'A single MCP server to drive all of it.',
  body: 'Expose the entire daemon over stdio (mc mcp serve) or HTTP (POST /api/mcp). Any external agent can create sessions, steer running turns, wait on results, and schedule recurring automations.',
  points: [
    'Create, message, inspect, and wait on sessions from any MCP-compatible client',
    'Schedule cron, interval, or one-shot automations that launch full sessions in your repos',
    'Optional inactivity TTLs on MCP-created sessions so ephemeral runs clean up automatically',
  ],
  tools: [
    'create_session',
    'send_message',
    'wait_for_session',
    'wait_idle',
    'get_session_status',
    'create_automation',
  ],
  mcpSnippetLabel: '.mcp.json · drive mahcode from any agent',
  mcpSnippet: `{
  "mcpServers": {
    "mahcode": {
      "command": "mc",
      "args": ["mcp", "serve"]
    }
  }
}`,
};

export const CONNECTED_SECTION = {
  eyebrow: '03 · EVERYTHING CONNECTED',
  title: 'Your PC daemon, in your pocket—with zero open ports.',
  body: 'iPhone and Android apps reach the daemon on your PC through a tiny relay you host yourself. On the PC, the exact same daemon powers the Ratatui TUI and the Web or macOS GUI.',
  points: [
    'End-to-end encrypted with Noise IK (Noise_IK_25519_ChaChaPoly_BLAKE2s)—the relay forwards only opaque bytes',
    'Daemon dials out over WSS behind NAT, so there are no open ports or VPNs to maintain',
    'QR + 6-digit verification pairing (mc relay pair) and instant per-device revocation (mc relay revoke)',
  ],
};

export const FOOTPRINT_SECTION = {
  title: 'Basically no memory impact.',
  subtitle: 'Pure Rust · single binary',
  stats: [
    {
      value: 'Under 20 MB',
      label: 'mahcode daemon on a Mac with live sessions (~18 MB measured resident memory)',
    },
    {
      value: '~3 MiB',
      label: 'Relay pod running in Kubernetes (measured resident memory)',
    },
    {
      value: '~46 MiB',
      label: 'Cloud daemon pod in Kubernetes (measured resident memory)',
    },
  ],
  footnote: 'Resident memory measured on a running install, Nov 2026.',
};

export const SURFACES_SECTION = {
  eyebrow: 'SURFACES & INSTALL',
  title: 'Built in Rust. Ready to run.',
  surfaces: [
    {
      tag: 'mahcode-tui',
      title: 'Ratatui TUI',
      desc: 'Syntect code highlighting, collapsible thinking drawer, streaming tool cards, and subagent inspection.',
    },
    {
      tag: 'Web & macOS',
      title: 'Embedded UI + macOS App',
      desc: 'React Web UI compiled into the daemon binary, plus a native Keychain-backed macOS app.',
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
    command: `git clone https://github.com/mahcodeorg/mahcode.git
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
