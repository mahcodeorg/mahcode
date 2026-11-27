export interface CrateEntry {
  name: string;
  role: string;
}

export const WORKSPACE_CRATES: CrateEntry[] = [
  { name: 'mahcode-core', role: 'Session models, SystemEvent bus, AsyncTool trait, ProcessHost, hooks' },
  { name: 'mahcode-tools', role: 'Standard tool suite (read, write, edit, patch, shell, grep, glob, todo, question, skill, subagent)' },
  { name: 'mahcode-provider', role: 'Unified LLM streaming client (Anthropic, OpenAI, Gemini, ChatGPT subscription, OpenAI-compatible gateways)' },
  { name: 'mahcode-agent', role: 'Session runner loop, hierarchical subagent manager, compactor, watchdog' },
  { name: 'mahcode-server', role: 'Axum REST/WebSocket daemon, SQLite + JSONL persistence, MCP server, relay client, embedded Web UI' },
  { name: 'mahcode-tui', role: 'Ratatui terminal client with Syntect highlighting, tool cards, and subagent drawers' },
  { name: 'mahcode-cli', role: 'Binary entry point, OS service management (launchd/systemd), stdio MCP proxy, relay CLI' },
  { name: 'mahcode-browser', role: 'Optional Cargo feature (`browser`) for native-messaging Chrome/Chromium CDP control' },
];

export const INSTALL_STEPS = [
  {
    label: '1. Clone and deploy',
    command: `git clone https://github.com/nchanged/mahcode.git
cd mahcode
./deploy.sh mc          # builds release binary, installs ~/.cargo/bin/mahcode + mc alias, starts daemon`,
  },
  {
    label: '2. Launch the TUI or Web UI',
    command: `mc                      # opens the interactive Ratatui TUI (auto-starts daemon)
mc web                  # opens the embedded Web UI at http://127.0.0.1:4040/`,
  },
  {
    label: '3. Manage the OS service (launchd / systemd)',
    command: `mc server status        # pid, uptime, binary path, /api/health
mc server logs -f       # follow daemon logs
mc server restart       # reload after config or binary updates`,
  },
];
