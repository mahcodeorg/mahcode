export const HERO_DATA = {
  eyebrow: 'RUST 2024 · DAEMON + TUI + MCP',
  headline: 'One daemon for every coding agent.',
  lede: 'Run Claude Code, Codex CLI, Antigravity, and mahcode’s own Rust harness under one session API, one Ratatui TUI, and one Noise-encrypted relay.',
  primaryCta: { label: 'Install mahcode', href: '#install' },
  secondaryCta: { label: 'MCP tools', href: '#mcp' },
  codeLabel: 'mc mcp serve · stdio',
  codeStatus: 'JSON-RPC 2.0',
  codeSnippet: `$ mc mcp serve

{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{
  "name":"create_session",
  "arguments":{
    "directory":"/Users/dev/api-service",
    "model":"claude-code/opus",
    "ttl_seconds":3600
  }
}}

{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{
  "name":"send_message",
  "arguments":{
    "session_id":"9f4c2a1b-...",
    "content":"Run cargo test and fix auth.",
    "mode":"auto",
    "wait":true,
    "stream":true
  }
}}`,
};

export interface McpToolItem {
  name: string;
  args: string;
  summary: string;
}

export const MCP_TOOLS: McpToolItem[] = [
  {
    name: 'create_session',
    args: 'directory, model?, agent?, ttl_seconds?, browser?',
    summary: 'Spawn an isolated session in a workspace, with optional 300s–90d inactivity TTL or pinned Chromium instance.',
  },
  {
    name: 'send_message',
    args: 'session_id, content, mode: auto|steer|queue, wait?, stream?',
    summary: 'Start a turn or inject a steer into a running turn at the next safe step boundary, with opt-in token streaming.',
  },
  {
    name: 'wait_for_session / wait_idle',
    args: 'session_id, timeout_seconds (≤ 600)',
    summary: 'Event-bus wait until the session tree goes idle or asks a question — no polling loops.',
  },
  {
    name: 'search_sessions & get_session_logs',
    args: 'query, directory, around_index, include_thinking',
    summary: 'Fuzzy-search sessions and inspect paginated transcripts with chronological context windows.',
  },
  {
    name: 'automations',
    args: 'create_automation, list_automations, run_automation, preview_schedule',
    summary: 'Schedule cron, interval, or one-shot prompts with live next-5-run previews.',
  },
  {
    name: 'register_model & get_models',
    args: 'model_id, provider_name, base_url, context_window_tokens',
    summary: 'Inspect discovered models or register an OpenAI-compatible gateway in config.toml.',
  },
];

export const MCP_SNIPPETS = {
  inbound: `{
  "mcpServers": {
    "mahcode": {
      "command": "mc",
      "args": ["mcp", "serve"]
    }
  }
}`,
  remote: `# On your laptop: pair with a remote daemon over the relay
mc mcp pair "mahcode://pair?..." --name work-mac
mc mcp serve --relay work-mac`,
  trust: `# Discovers .codex/config.toml, .mcp.json, and .mc/mcp.json
mahcode mcp trust      # allow project-local MCP servers
mahcode mcp untrust    # revoke trust for this repo`,
};
