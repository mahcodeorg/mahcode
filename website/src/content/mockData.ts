import type { BotAvatarMood, BotSlug } from './bots';

export interface MockProject {
  name: string;
  sessions: { title: string; active?: boolean; running?: boolean; branch?: string }[];
}

export const WORKSPACE_PROJECTS: MockProject[] = [
  {
    name: 'acme-api',
    sessions: [
      { title: 'retry-backoff worker', active: true, running: true, branch: 'worktree/retry-backoff' },
      { title: 'PR triage · 09:00' },
    ],
  },
  {
    name: 'trading',
    sessions: [{ title: 'Market Desk · alert rule' }],
  },
  {
    name: 'homelab',
    sessions: [{ title: 'Ops Watch · relay health' }],
  },
];

export const PHONE_SESSIONS = [
  { name: 'retry-backoff', active: true },
  { name: 'pr-triage', active: false },
  { name: 'release-notes', active: false },
];

export const TOPOLOGY_BOTS: { name: string; slug: BotSlug; mood: BotAvatarMood }[] = [
  { name: 'Repo Maintainer', slug: 'shiba', mood: 'happy' },
  { name: 'Release Scout', slug: 'arctic-fox', mood: 'thinking' },
  { name: 'Docs Keeper', slug: 'tabby-kitten', mood: 'idle' },
  { name: 'Spec Critic', slug: 'midnight-owl', mood: 'question' },
];

export const TOPOLOGY_PHONE_SESSIONS = [
  { name: 'Repo Maintainer', active: true },
  { name: 'Market Desk', active: false },
];
