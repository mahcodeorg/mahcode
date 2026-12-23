import amberIndustrialSrc from '../assets/bots/amber-industrial.webp';
import arcticFoxSrc from '../assets/bots/arctic-fox.webp';
import axolotlSrc from '../assets/bots/axolotl.webp';
import babyDragonSrc from '../assets/bots/baby-dragon.webp';
import capybaraSrc from '../assets/bots/capybara.webp';
import coralCatSrc from '../assets/bots/coral-cat.webp';
import koalaSrc from '../assets/bots/koala.webp';
import lavenderAntennaSrc from '../assets/bots/lavender-antenna.webp';
import midnightOwlSrc from '../assets/bots/midnight-owl.webp';
import mintCubeSrc from '../assets/bots/mint-cube.webp';
import otterSrc from '../assets/bots/otter.webp';
import redPandaSrc from '../assets/bots/red-panda.webp';
import retroGameboySrc from '../assets/bots/retro-gameboy.webp';
import shibaSrc from '../assets/bots/shiba.webp';
import tabbyKittenSrc from '../assets/bots/tabby-kitten.webp';
import tealAstronautSrc from '../assets/bots/teal-astronaut.webp';

export type BotAvatarMood = 'idle' | 'thinking' | 'happy' | 'question' | 'sleepy';

export type BotSlug =
  | 'arctic-fox'
  | 'red-panda'
  | 'tabby-kitten'
  | 'capybara'
  | 'shiba'
  | 'otter'
  | 'mint-cube'
  | 'lavender-antenna'
  | 'coral-cat'
  | 'amber-industrial'
  | 'koala'
  | 'baby-dragon'
  | 'midnight-owl'
  | 'teal-astronaut'
  | 'axolotl'
  | 'retro-gameboy';

export interface BotAsset {
  slug: BotSlug;
  label: string;
  src: string;
}

export const BOT_ASSETS: Readonly<Record<BotSlug, BotAsset>> = {
  'arctic-fox': { slug: 'arctic-fox', label: 'Arctic Fox', src: arcticFoxSrc },
  'red-panda': { slug: 'red-panda', label: 'Red Panda', src: redPandaSrc },
  'tabby-kitten': { slug: 'tabby-kitten', label: 'Tabby Kitten', src: tabbyKittenSrc },
  capybara: { slug: 'capybara', label: 'Capybara', src: capybaraSrc },
  shiba: { slug: 'shiba', label: 'Shiba', src: shibaSrc },
  otter: { slug: 'otter', label: 'Otter', src: otterSrc },
  'mint-cube': { slug: 'mint-cube', label: 'Mint Cube', src: mintCubeSrc },
  'lavender-antenna': { slug: 'lavender-antenna', label: 'Lavender Antenna', src: lavenderAntennaSrc },
  'coral-cat': { slug: 'coral-cat', label: 'Coral Cat', src: coralCatSrc },
  'amber-industrial': { slug: 'amber-industrial', label: 'Amber Industrial', src: amberIndustrialSrc },
  koala: { slug: 'koala', label: 'Koala', src: koalaSrc },
  'baby-dragon': { slug: 'baby-dragon', label: 'Baby Dragon', src: babyDragonSrc },
  'midnight-owl': { slug: 'midnight-owl', label: 'Midnight Owl', src: midnightOwlSrc },
  'teal-astronaut': { slug: 'teal-astronaut', label: 'Teal Astronaut', src: tealAstronautSrc },
  axolotl: { slug: 'axolotl', label: 'Axolotl', src: axolotlSrc },
  'retro-gameboy': { slug: 'retro-gameboy', label: 'Pocket Console', src: retroGameboySrc },
};

export const BOT_AVATAR_MOOD_FRAME: Readonly<Record<BotAvatarMood, number>> = {
  idle: 0,
  thinking: 2,
  happy: 3,
  question: 4,
  sleepy: 5,
};

export interface HeroBotCard {
  id: string;
  name: string;
  role: string;
  project: string;
  avatar: BotSlug;
  mood: BotAvatarMood;
  status: 'Active' | 'Thinking' | 'Needs OK' | 'Idle' | 'Scheduled';
  tone: 'ok' | 'violet' | 'copper' | 'muted';
  contextUsed: string;
  activity: string;
  workers: string;
  schedule?: string;
  model: string;
  messages: {
    from: 'user' | 'bot' | 'worker' | 'telegram';
    text: string;
    meta: string;
  }[];
  facts: string[];
}

export const HERO_BOT_CAST: HeroBotCard[] = [
  {
    id: 'maintainer',
    name: 'Repo Maintainer',
    role: 'PR triage & worktrees',
    project: 'acme-api',
    avatar: 'shiba',
    mood: 'happy',
    status: 'Active',
    tone: 'ok',
    contextUsed: '42k / 300k',
    activity: 'Worker finished retry-backoff patch',
    workers: '2 workers · 1 schedule',
    schedule: 'Daily · 09:00',
    model: 'deepseek-v4.1-flash',
    messages: [
      {
        from: 'worker',
        text: '[worker "retry-backoff" finished: completed] Fixed 429 jitter window; 28 tests pass on feat/retry-backoff.',
        meta: 'auto wake-up · 2m ago',
      },
      {
        from: 'bot',
        text: 'Reviewed the diff—looks clean and minimal. I updated Bot Context with the new retry ceiling (4s max) and pinged you on Telegram.',
        meta: 'Repo Maintainer · just now',
      },
      {
        from: 'telegram',
        text: 'Sent to Telegram: "Retry patch green (28/28). Ready for merge?"',
        meta: 'send_telegram · swipe-reply linked',
      },
    ],
    facts: [
      'Max retry backoff is 4s in src/http/retry.rs',
      'Always spawn coding changes in workspace: "new"',
    ],
  },
  {
    id: 'release',
    name: 'Release Scout',
    role: 'Nightly builds & changelog',
    project: 'acme-api',
    avatar: 'arctic-fox',
    mood: 'thinking',
    status: 'Thinking',
    tone: 'violet',
    contextUsed: '68k / 300k',
    activity: 'Checking CI matrix & drafting notes',
    workers: '1 worker · 1 schedule',
    schedule: 'Weekdays · 18:00',
    model: 'native/sonnet',
    messages: [
      {
        from: 'user',
        text: 'Collect merged PRs since Monday and draft release highlights.',
        meta: 'you · 6m ago',
      },
      {
        from: 'bot',
        text: 'Scanning 14 merged commits and grouping breaking notes vs fixes. I will message Docs Keeper once the table is ready.',
        meta: 'Release Scout · thinking',
      },
    ],
    facts: [
      'Release notes use plain bullets grouped by user impact',
      'Docs Keeper receives draft summary via send_message',
    ],
  },
  {
    id: 'artist',
    name: 'Avatar Artist',
    role: 'Animated sprite strips',
    project: 'design-lab',
    avatar: 'red-panda',
    mood: 'idle',
    status: 'Active',
    tone: 'ok',
    contextUsed: '19k / 300k',
    activity: '37 strips verified on #12141a',
    workers: '3 workers',
    model: 'gemini-helium',
    messages: [
      {
        from: 'user',
        text: 'Keep new avatars consistent at 6 frames, 1536×256.',
        meta: 'you · 40m ago',
      },
      {
        from: 'bot',
        text: 'Saved to Bot Context: idle, blink, thinking, happy, question, sleepy on #12141a. Ready for the next character.',
        meta: 'Avatar Artist · 39m ago',
      },
    ],
    facts: [
      'Sprite format: 1536×256 WebP, 6 frames of 256×256',
      'Background must match #12141a canvas exactly',
    ],
  },
  {
    id: 'trading',
    name: 'Market Desk',
    role: 'Alerts & journal bot',
    project: 'trading',
    avatar: 'coral-cat',
    mood: 'question',
    status: 'Needs OK',
    tone: 'copper',
    contextUsed: '112k / 300k',
    activity: 'Waiting for confirmation on alert rule',
    workers: '1 schedule',
    schedule: 'Every 30m',
    model: 'deepseek-v4.1-flash',
    messages: [
      {
        from: 'bot',
        text: 'Volatility crossed 2.4x baseline on ETH-PERP. Want me to tighten the Telegram alert threshold to 2.0x?',
        meta: 'Market Desk · needs input',
      },
      {
        from: 'telegram',
        text: 'Swipe-reply directly from Telegram to answer this bot.',
        meta: 'private chat · long-poll',
      },
    ],
    facts: [
      'Notify on Telegram only when spread > 2.0x 7d average',
      'Never execute trades automatically; alert & summarize only',
    ],
  },
  {
    id: 'gateway',
    name: 'Model Auditor',
    role: 'Free model catalog checks',
    project: 'llm-gateway',
    avatar: 'mint-cube',
    mood: 'idle',
    status: 'Scheduled',
    tone: 'ok',
    contextUsed: '34k / 300k',
    activity: 'Next audit in 2d 14h · MCP ready',
    workers: '1 schedule',
    schedule: 'Every 3d · 05:00',
    model: 'deepseek-v4.1-flash',
    messages: [
      {
        from: 'bot',
        text: 'Last audit: 11 healthy free models kept, 2 returning 404 removed. Full list recorded in Bot Context for rollback.',
        meta: 'Model Auditor · 9h ago',
      },
    ],
    facts: [
      'Keep providers disabled instead of deleting credentials',
      'Order enabled models by largest context window first',
    ],
  },
  {
    id: 'support',
    name: 'Docs Keeper',
    role: 'Guides & API references',
    project: 'acme-api',
    avatar: 'tabby-kitten',
    mood: 'happy',
    status: 'Active',
    tone: 'ok',
    contextUsed: '27k / 300k',
    activity: 'Synced README after bot-to-bot ping',
    workers: '1 worker',
    model: 'native/sonnet',
    messages: [
      {
        from: 'bot',
        text: 'Release Scout sent the merged PR list via send_message. I drafted updated MCP examples in docs/mcp.md.',
        meta: 'Docs Keeper · 12m ago',
      },
    ],
    facts: [
      'Keep CLI examples matched to real flags in scripts/',
      'Link directly to source files instead of copying schemas',
    ],
  },
  {
    id: 'errands',
    name: 'Errands Bot',
    role: 'Shopping & research lists',
    project: 'personal',
    avatar: 'koala',
    mood: 'sleepy',
    status: 'Idle',
    tone: 'muted',
    contextUsed: '14k / 300k',
    activity: 'Quiet a while · context saved in background',
    workers: '0 active',
    model: 'deepseek-v4.1-flash',
    messages: [
      {
        from: 'bot',
        text: 'Auto-saved 6 items to Bot Context after 40 quiet minutes. Just drop a link whenever you want to compare prices.',
        meta: 'Errands Bot · 6m ago',
      },
    ],
    facts: [
      'Compare local EU shipping and warranty length first',
      'Keep running shortlist in Bot Context across weeks',
    ],
  },
  {
    id: 'infra',
    name: 'Ops Watch',
    role: 'Relay & container health',
    project: 'homelab',
    avatar: 'amber-industrial',
    mood: 'idle',
    status: 'Scheduled',
    tone: 'ok',
    contextUsed: '51k / 300k',
    activity: 'Noise IK relay online · 0 open ports',
    workers: '1 schedule',
    schedule: 'Hourly',
    model: 'native/haiku',
    messages: [
      {
        from: 'bot',
        text: 'All 3 linked devices reachable over WSS relay. Disk at 41%, memory steady.',
        meta: 'Ops Watch · 18m ago',
      },
    ],
    facts: [
      'Alert via Telegram if relay reconnect loop exceeds 5m',
      'Never restart the daemon without explicit user OK',
    ],
  },
  {
    id: 'reviewer',
    name: 'Spec Critic',
    role: 'Plan & security reviews',
    project: 'acme-api',
    avatar: 'midnight-owl',
    mood: 'thinking',
    status: 'Thinking',
    tone: 'violet',
    contextUsed: '89k / 300k',
    activity: 'Auditing auth middleware changes',
    workers: '2 workers',
    model: 'native/opus',
    messages: [
      {
        from: 'bot',
        text: 'Found one missing constant-time token comparison on the new webhook route. Handing a focused patch to a worker session.',
        meta: 'Spec Critic · thinking',
      },
    ],
    facts: [
      'Flag any unauthenticated non-loopback endpoint immediately',
      'Prefer small, reviewable worktree diffs over sweeping edits',
    ],
  },
  {
    id: 'notes',
    name: 'Field Notes',
    role: 'Calm weekly digests',
    project: 'personal',
    avatar: 'capybara',
    mood: 'idle',
    status: 'Idle',
    tone: 'muted',
    contextUsed: '22k / 300k',
    activity: 'Last compacted cleanly · 3 turns kept',
    workers: '0 active',
    model: 'deepseek-v4.1-flash',
    messages: [
      {
        from: 'bot',
        text: 'Split-tail compaction kept your last 3 turns verbatim and distilled older threads into Bot Context.',
        meta: 'Field Notes · 2h ago',
      },
    ],
    facts: [
      'Friday digest summarizes finished tasks and open decisions',
      'Lossless split-tail preserves recent turns word for word',
    ],
  },
];

export const WORKSPACE_SIDEBAR_BOTS: {
  id: string;
  name: string;
  subtitle: string;
  avatar: BotSlug;
  mood: BotAvatarMood;
  statusText: string;
  statusTone: 'ok' | 'violet' | 'copper' | 'muted';
  contextPct: string;
  meta: string;
  active?: boolean;
}[] = [
  {
    id: 'ws-maintainer',
    name: 'Repo Maintainer',
    subtitle: 'PR triage & worktrees',
    avatar: 'shiba',
    mood: 'happy',
    statusText: 'Active',
    statusTone: 'ok',
    contextPct: '14%',
    meta: '2 workers · 1 schedule',
    active: true,
  },
  {
    id: 'ws-release',
    name: 'Release Scout',
    subtitle: 'Nightly builds & notes',
    avatar: 'arctic-fox',
    mood: 'thinking',
    statusText: 'Working',
    statusTone: 'violet',
    contextPct: '23%',
    meta: '1 worker · 1 schedule',
  },
  {
    id: 'ws-docs',
    name: 'Docs Keeper',
    subtitle: 'Guides & API reference',
    avatar: 'tabby-kitten',
    mood: 'idle',
    statusText: 'Idle',
    statusTone: 'muted',
    contextPct: '9%',
    meta: '1 worker',
  },
  {
    id: 'ws-critic',
    name: 'Spec Critic',
    subtitle: 'Security & plan review',
    avatar: 'midnight-owl',
    mood: 'question',
    statusText: 'Needs OK',
    statusTone: 'copper',
    contextPct: '30%',
    meta: '2 workers',
  },
];
