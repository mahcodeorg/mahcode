export const HERO_CONTENT = {
  eyebrow: 'Project Bots · Bot Context · MCP-first · Pure Rust 2024',
  headlineLines: ['Hire a bot.', 'Keep chatting.', 'It remembers.'],
  lede: 'mahcode is a light, worry-free agent daemon. Create a dedicated bot for each task, keep chatting with it, and let it handle its own context—Bot Context plus lossless split-tail compaction. Bots spawn worker sessions in isolated git worktrees, talk to each other, and wake you on Telegram when it matters.',
  primaryCta: { label: 'Install mahcode', to: '/install' },
  secondaryCta: { label: 'All downloads', to: '/download' },
  repoCta: { label: 'View source on GitHub' },
  enginesStrip: [
    'Project Bots',
    'Bot Context',
    'MCP-first',
    'Telegram',
    'Worker worktrees',
    'Remote relay',
  ],
};

export interface BotFeature {
  id: string;
  icon: 'brain' | 'scissors' | 'zap' | 'calendar' | 'messages' | 'telegram' | 'plug' | 'shield' | 'worktree';
  tone: 'accent' | 'violet' | 'ok' | 'sky';
  title: string;
  body: string;
  tag: string;
  wide?: boolean;
}

export const BOT_FEATURES_SECTION = {
  eyebrow: '01 · ONE BOT PER TASK',
  title: 'Bots that do the work—and remember what matters.',
  body: 'Create as many dedicated bots as you need in each project. Every bot keeps a persistent chat, maintains its own Bot Context page, and runs workers for the heavy lifting. No context anxiety, no re-explaining yourself.',
  features: [
    {
      id: 'context',
      icon: 'brain',
      tone: 'accent',
      title: 'Bot Context that stays clean',
      body: 'Each bot maintains its own Bot Context page—the durable facts, decisions, and preferences that matter. It refreshes silently in the background after ~40 quiet minutes and right after compaction, so a fresh thread still knows the score.',
      tag: 'Bot Context · refreshed after compaction · ~40 quiet min',
    },
    {
      id: 'compaction',
      icon: 'scissors',
      tone: 'violet',
      title: 'Lossless split-tail compaction',
      body: 'No compacting worry. When a bot’s context nears the threshold, older turns are distilled into Bot Context while the most recent turns are kept verbatim—so the conversation continues without losing the thread.',
      tag: 'Lossless split-tail · keep last 3 turns · threshold 300k',
    },
    {
      id: 'wake',
      icon: 'zap',
      tone: 'ok',
      title: 'Bots wake up when workers finish',
      body: 'Bots spawn worker sessions for coding and long jobs, then go back to sleep. When a worker finishes, the bot wakes automatically, reads the result, updates its context, and decides what happens next.',
      tag: 'worker finished → bot wakes → context updated',
    },
    {
      id: 'schedules',
      icon: 'calendar',
      tone: 'accent',
      title: 'Schedules that target a bot',
      body: 'Cron, interval, or one-shot automations can deliver into a specific bot via target_bot_id. Your bot checks builds every morning, reviews PRs after standup, and sends a digest before you ask.',
      tag: 'create_automation · target_bot_id',
    },
    {
      id: 'b2b',
      icon: 'messages',
      tone: 'violet',
      title: 'Bots can talk to each other',
      body: 'Bots are sessions, and sessions can send_message to each other. Release Scout asks Docs Keeper for a final read; Spec Critic hands a security note to Repo Maintainer. No human relay required.',
      tag: 'send_message bot → bot',
    },
    {
      id: 'telegram',
      icon: 'telegram',
      tone: 'sky',
      title: 'Telegram built in',
      body: 'Connect Telegram under Settings → Integrations → Telegram. Your bot sends progress with the send_telegram tool; swipe-reply on a message and it routes straight back to the bot that sent it.',
      tag: 'Settings → Integrations → Telegram · swipe-reply',
    },
    {
      id: 'mcp',
      icon: 'plug',
      tone: 'violet',
      title: 'MCP-first: everything is controllable',
      body: 'Sessions, steering, waits, logs, schedules, bots, memory, browser tools—all exposed through mahcode’s MCP server over stdio, HTTP, or your relay. Point any MCP client at it and drive the daemon from anywhere.',
      tag: 'mahcode mcp serve · POST /api/mcp',
    },
    {
      id: 'worktree',
      icon: 'worktree',
      tone: 'ok',
      title: 'Workers in isolated worktrees',
      body: 'A bot hands coding work to worker sessions running in isolated git worktrees. Steer a live turn, queue a follow-up, and keep your working tree untouched while the bot coordinates.',
      tag: 'workspace: "new" · steer · queue',
    },
    {
      id: 'browser',
      icon: 'shield',
      tone: 'accent',
      title: 'Optional browser control & memory',
      body: 'Enable the browser module when a bot needs a real signed-in Chrome tab—with per-session pinning and domain rules. Long-term memory tools keep preferences and project facts across sessions.',
      tag: 'browser tools · memory_remember · memory_search',
    },
  ] satisfies BotFeature[],
};

export const HOW_SECTION = {
  eyebrow: '02 · HOW A BOT WORKS',
  title: 'Create it. Chat with it. Stop worrying about context.',
  body: 'A bot feels like a teammate, not a terminal session. Here is the whole loop—nothing to babysit.',
  steps: [
    {
      title: 'Create a dedicated bot in your project',
      text: 'Give it a name, an avatar, and a short charter. One bot per task keeps instructions focused and the chat history searchable.',
    },
    {
      title: 'Just keep chatting',
      text: 'Talk normally. The bot maintains its own Bot Context page instead of asking you to repeat yourself, and it only spends a worker session when there is real work to do.',
    },
    {
      title: 'Workers do the coding',
      text: 'The bot spawns worker sessions in isolated git worktrees, steers live turns when needed, and wakes back up when they finish.',
    },
    {
      title: 'You hear about it where you already are',
      text: 'Bot-to-bot messages coordinate the team, schedules kick things off, and Telegram brings decisions to your phone—reply right from the chat.',
    },
  ],
};

export const TELEGRAM_SECTION = {
  eyebrow: '03 · BOTS IN YOUR POCKET',
  title: 'Telegram notifications that reply straight to the right bot.',
  body: 'Connect your bot token once under Settings → Integrations → Telegram, then let bots message you. Swipe-reply to a bot’s message and the reply is routed to the bot that sent it—no confusion when several bots are active.',
  points: [
    'Bots send progress and questions with the send_telegram tool',
    'Swipe-reply routes the answer back to the bot that sent the message',
    'Works alongside the Web UI, TUI, and remote apps',
  ],
  mock: {
    botName: 'Repo Maintainer',
    handle: '@acme_api_bot',
    messages: [
      {
        from: 'bot',
        tone: 'accent',
        sender: 'Repo Maintainer',
        text: 'Retry patch is green (28/28). Ready to merge feat/retry-backoff?',
        meta: '09:41',
      },
      {
        from: 'user',
        tone: 'out',
        sender: 'You',
        reply: 'Replying to Repo Maintainer: “Retry patch is green…”',
        text: 'Yes—merge it and ping Docs Keeper to update the retry notes.',
        meta: '09:42 · delivered to Repo Maintainer',
      },
      {
        from: 'bot',
        tone: 'accent',
        sender: 'Repo Maintainer',
        text: 'Merged. Docs Keeper has the summary and is drafting the note now.',
        meta: '09:42',
      },
    ],
  },
};

export const WORKSPACE_SECTION = {
  eyebrow: '04 · THE BOT WORKSPACE',
  title: 'A calm home for every bot.',
  body: 'Open a project and see its bots, their chats, and what they are doing right now. The overview shows schedules, managed sessions, connected MCP servers, Bot Context facts, and the compaction state—so you always know where things stand.',
  points: [
    'Project sidebar with all your bots and their managed sessions',
    'Bot Context facts at a glance—no digging through old chats',
    'Lossless split-tail compaction status and one-click Compact now',
    'Schedules, connected MCP servers, and worker runs in one place',
  ],
};

export const MCP_SECTION = {
  eyebrow: '05 · MCP FIRST',
  title: 'Everything the daemon does, an MCP client can do.',
  body: 'mahcode exposes its full control surface as an MCP server—over stdio, HTTP with streaming, or your Noise IK relay. Create and steer sessions, wait for completion without polling, search logs, manage bots and schedules, and call memory or browser tools.',
  points: [
    'Bots over MCP: list_bots, bot_get, bot_update, bot_compact',
    'Sessions: create_session, send_message, wait_for_session, get_session_logs, search_sessions',
    'Schedules: create_automation with target_bot_id to deliver into a bot',
    'Memory and browser tools on the same server',
  ],
  tools: [
    {
      name: 'list_bots',
      summary: 'List a project’s bots with status, context usage, and their managed sessions.',
      group: 'Bots',
    },
    {
      name: 'bot_get',
      summary: 'Read a bot’s settings, live status, and latest compaction checkpoint.',
      group: 'Bots',
    },
    {
      name: 'bot_update',
      summary: 'Update a bot’s name, description, instructions, context, or compaction settings.',
      group: 'Bots',
    },
    {
      name: 'bot_compact',
      summary: 'Trigger a lossless split-tail compaction for a bot on demand.',
      group: 'Bots',
    },
    {
      name: 'create_session',
      summary: 'Create an isolated session in any directory with optional model, profile, TTL, and browser pin.',
      group: 'Sessions',
    },
    {
      name: 'send_message',
      summary: 'Start a turn, steer a running turn, queue a follow-up, or message another bot—with optional token streaming.',
      group: 'Sessions',
    },
    {
      name: 'wait_for_session',
      summary: 'Block server-side until the session is idle, fails, or asks a question—zero polling.',
      group: 'Sessions',
    },
    {
      name: 'get_session_logs',
      summary: 'Read paginated transcripts with fuzzy query search and around_index context windows.',
      group: 'Sessions',
    },
    {
      name: 'create_automation',
      summary: 'Schedule cron, interval, or one-shot runs in a project—or target a bot with target_bot_id.',
      group: 'Schedules',
    },
    {
      name: 'memory_search',
      summary: 'Search durable memory across global and project scope; memory_remember saves new facts.',
      group: 'Tools',
    },
  ],
  toolGroups: ['All', 'Bots', 'Sessions', 'Schedules', 'Tools'],
  snippets: [
    {
      id: 'stdio',
      label: 'Local stdio (.mcp.json)',
      status: 'JSON-RPC 2.0',
      code: `{
  "mcpServers": {
    "mahcode": {
      "command": "mahcode",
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
      "command": "mahcode",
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

export const WORKFLOW_SECTION = {
  eyebrow: '06 · HIERARCHICAL WORK',
  title: 'Bots coordinate. Workers code. You stay in charge.',
  body: 'The bot is the manager: it holds the plan, talks to other bots, and spawns worker sessions for focused coding. Workers run in isolated git worktrees, and you can steer or queue turns at any moment.',
  pillars: [
    {
      eyebrow: 'Live turn control',
      title: 'Steer mid-flight instead of aborting',
      body: 'Send a correction while a worker is still running. Steer injects at the next safe step boundary; Queue holds the follow-up until the session is idle.',
      highlights: [
        'Works from the TUI, Web UI, phone, Telegram, and MCP send_message',
        'Steers never drop silently if a turn finishes first',
        'Live token and elapsed-time meters in every session header',
      ],
      codeTag: 'mode: "steer" | "queue"',
    },
    {
      eyebrow: 'Branch isolation',
      title: 'Per-session git worktrees built in',
      body: 'Spin up a worker in its own git worktree so parallel work never collides. Bots can create, inspect, and hand off worktrees without touching your working tree.',
      highlights: [
        'Dedicated working directory per worker session',
        'Inspect dirty status, branches, and checkout state',
        'Unified diff and shell cards across every session',
      ],
      codeTag: 'workspace: "new"',
    },
    {
      eyebrow: 'Subagents & profiles',
      title: 'Reusable Markdown agent profiles',
      body: 'Define focused helpers in .mahcode/agents/*.md with model overrides and tool allowlists. Delegate in the foreground or background; results come back to the parent automatically.',
      highlights: [
        'Background subagents deliver results to the parent inbox',
        'View-only drawers keep child logs out of the main transcript',
        'Profiles load from .mahcode/agents and ~/.config/mahcode/agents',
      ],
      codeTag: 'tools: ["read", "grep", "shell"]',
    },
  ],
  automations: {
    eyebrow: 'Schedules & browser control',
    title: 'Recurring work that reaches the right bot.',
    body: 'Schedule cron, interval (≥ 300s), or one-shot runs inside any project with optional TTL auto-cleanup. Point a schedule at a bot with target_bot_id so the bot handles it in its own chat. Need browser verification? Enable the browser module to pin sessions to your real signed-in Chrome.',
    points: [
      'Manage schedules from the Web UI, TUI, REST API, or MCP create_automation',
      'Inactivity ttl_seconds automatically cleans up ephemeral runs',
      'Per-session Chrome pinning with domain rules when the browser module is enabled',
    ],
  },
};

export const CONNECTED_SECTION = {
  eyebrow: '07 · REMOTE ACCESS WITHOUT OPEN PORTS',
  title: 'Your bots, in your pocket—through your own relay.',
  body: 'Reach your home Mac, Linux workstation, or cloud pod from iPhone, Android, macOS, or a remote MCP client without port-forwarding, Tailscale, or VPNs. Your daemon dials out to a relay you host; nothing listens publicly on your machine.',
  points: [
    'Noise IK end-to-end encryption (Noise_IK_25519_ChaChaPoly_BLAKE2s): the relay forwards only opaque bytes',
    'Daemon dials out over WSS behind NAT—zero open ports',
    'QR + 6-digit verification pairing and instant per-device revocation',
    'Web UI, TUI, macOS, Linux, and mobile thin clients over the same relay',
  ],
  commands: [
    { step: '1. Enroll daemon', cmd: 'mahcode relay connect https://relay.example.com --name "Work Mac"' },
    { step: '2. Pair device', cmd: 'mahcode relay pair   # scan QR, confirm 6-digit code' },
    { step: '3. Revoke anytime', cmd: 'mahcode relay revoke <device-id>' },
  ],
};

export const SURFACES_SECTION = {
  eyebrow: '08 · SURFACES',
  title: 'Every surface. Running in minutes.',
  surfaces: [
    {
      tag: 'TUI',
      title: 'Terminal UI',
      desc: 'Syntax-highlighted diffs, collapsible thinking drawers, streaming tool cards, and bot inspection.',
    },
    {
      tag: 'Web UI + macOS',
      title: 'Web UI & macOS app',
      desc: 'The Web UI is served directly by the daemon; the native macOS client connects to local or relayed daemons.',
    },
    {
      tag: 'iOS & Android',
      title: 'Mobile clients',
      desc: 'Keychain / Keystore-backed native apps pairing over QR to your self-hosted Noise IK relay.',
    },
    {
      tag: 'Browser module',
      title: 'Optional Chrome control',
      desc: 'Let bots use your real Chrome tabs and sign-ins with per-session pinning and domain rules.',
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
    frameLabel: 'Paste into your coding agent',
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
./deploy.sh mahcode   # builds release, installs ~/.cargo/bin/mahcode

# Or run the multi-arch container image:
docker pull ghcr.io/mahcodeorg/mahcode:latest`,
  },
];

export const FINAL_CTA = {
  title: 'Hire your first bot. Keep the subscriptions you already pay for.',
  body: 'Free, open source under MIT OR Apache-2.0, and built in Rust without Electron bloat. Install the daemon, create a bot, and start chatting.',
};
