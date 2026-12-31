// Pure model for the Settings module: nav groups, filtering and `#/settings/<section>` deep links.

import {
  CalendarClock,
  Bell,
  Gauge,
  Info,
  Keyboard,
  Mic,
  Palette,
  Plug,
  Send,
  Server,
  ShieldCheck,
  SlidersHorizontal,
  Smartphone,
  Sparkles,
  Wrench,
  type LucideIcon,
} from 'lucide-react';

export type SettingsSectionId =
  | 'general'
  | 'appearance'
  | 'notifications'
  | 'keyboard'
  | 'models'
  | 'utility'
  | 'speech'
  | 'permissions'
  | 'automations'
  | 'mcp'
  | 'telegram'
  | 'server'
  | 'devices'
  | 'quota'
  | 'about';

export interface SettingsSectionDef {
  id: SettingsSectionId;
  label: string;
  /** Extra words the nav filter matches on. */
  keywords: string;
  /** Crisp icon shown inside the nav tile. */
  icon: LucideIcon;
  /** Theme-aware soft tinted background + foreground classes for the icon tile. */
  iconClass: string;
  /** Listed only where push can work: the phone apps and the Mac app. */
  needsPush?: boolean;
}

export interface SettingsNavGroup {
  heading: string;
  sections: SettingsSectionDef[];
}

export const SETTINGS_NAV: SettingsNavGroup[] = [
  {
    heading: 'App',
    sections: [
      {
        id: 'general',
        label: 'General',
        keywords: 'composer send enter message status bar',
        icon: SlidersHorizontal,
        iconClass: 'bg-accent/15 text-accent ring-accent/25',
      },
      {
        id: 'appearance',
        label: 'Appearance',
        keywords: 'theme dark light text size font sidebar panel layout',
        icon: Palette,
        iconClass: 'bg-violet-500/15 text-violet-600 ring-violet-500/25 dark:text-violet-300',
      },
      {
        id: 'notifications',
        label: 'Notifications',
        keywords: 'push alerts finished questions permission banner test',
        icon: Bell,
        iconClass: 'bg-yellow-500/15 text-yellow-700 ring-yellow-500/25 dark:text-yellow-300',
        needsPush: true,
      },
      {
        id: 'keyboard',
        label: 'Keyboard',
        keywords: 'shortcuts keys hotkeys bindings',
        icon: Keyboard,
        iconClass: 'bg-amber-500/15 text-amber-600 ring-amber-500/25 dark:text-amber-300',
      },
    ],
  },
  {
    heading: 'Agents',
    sections: [
      {
        id: 'models',
        label: 'Models & providers',
        keywords: 'llm provider api key context reasoning',
        icon: Sparkles,
        iconClass: 'bg-indigo-500/15 text-indigo-600 ring-indigo-500/25 dark:text-indigo-300',
      },
      {
        id: 'utility',
        label: 'Utility models',
        keywords: 'general private background compact compaction shorten handoff summary notes defaults new bots parallel calls',
        icon: Wrench,
        iconClass: 'bg-lime-500/15 text-lime-700 ring-lime-500/25 dark:text-lime-300',
      },
      {
        id: 'speech',
        label: 'Speech recognition',
        keywords: 'voice messages transcription audio microphone parakeet',
        icon: Mic,
        iconClass: 'bg-orange-500/15 text-orange-600 ring-orange-500/25 dark:text-orange-300',
      },
      {
        id: 'permissions',
        label: 'Permissions',
        keywords: 'approval access edits ask full',
        icon: ShieldCheck,
        iconClass: 'bg-emerald-500/15 text-emerald-600 ring-emerald-500/25 dark:text-emerald-300',
      },
      {
        id: 'automations',
        label: 'Automations',
        keywords: 'schedule cron prompts',
        icon: CalendarClock,
        iconClass: 'bg-cyan-500/15 text-cyan-600 ring-cyan-500/25 dark:text-cyan-300',
      },
      {
        id: 'mcp',
        label: 'MCP servers',
        keywords: 'tools model context protocol',
        icon: Plug,
        iconClass: 'bg-fuchsia-500/15 text-fuchsia-600 ring-fuchsia-500/25 dark:text-fuchsia-300',
      },
    ],
  },
  {
    heading: 'Integrations',
    sections: [
      {
        id: 'telegram',
        label: 'Telegram',
        keywords: 'integrations bot botfather chat phone messages link',
        icon: Send,
        iconClass: 'bg-sky-500/15 text-sky-600 ring-sky-500/25 dark:text-sky-300',
      },
    ],
  },
  {
    heading: 'Daemon',
    sections: [
      {
        id: 'server',
        label: 'Server',
        keywords: 'daemon connection host machine switch',
        icon: Server,
        iconClass: 'bg-blue-500/15 text-blue-600 ring-blue-500/25 dark:text-blue-300',
      },
      {
        id: 'devices',
        label: 'Devices & relay',
        keywords: 'paired phone revoke relay',
        icon: Smartphone,
        iconClass: 'bg-teal-500/15 text-teal-600 ring-teal-500/25 dark:text-teal-300',
      },
      {
        id: 'quota',
        label: 'Quota',
        keywords: 'usage limits warmup',
        icon: Gauge,
        iconClass: 'bg-rose-500/15 text-rose-600 ring-rose-500/25 dark:text-rose-300',
      },
    ],
  },
  {
    heading: 'About',
    sections: [
      {
        id: 'about',
        label: 'About',
        keywords: 'version build host',
        icon: Info,
        iconClass: 'bg-slate-500/15 text-slate-600 ring-slate-500/25 dark:text-slate-300',
      },
    ],
  },
];

export const DEFAULT_SECTION: SettingsSectionId = 'general';

export const ALL_SECTIONS: SettingsSectionDef[] = SETTINGS_NAV.flatMap((g) => g.sections);

export function isSectionId(value: string | null | undefined): value is SettingsSectionId {
  return ALL_SECTIONS.some((s) => s.id === value);
}

export function sectionLabel(id: SettingsSectionId): string {
  return ALL_SECTIONS.find((s) => s.id === id)?.label ?? id;
}

/** The nav of this platform: without push its section is left out. */
export function platformNav(hasPush: boolean, groups: SettingsNavGroup[] = SETTINGS_NAV): SettingsNavGroup[] {
  if (hasPush) return groups;
  return groups.map((g) => ({ ...g, sections: g.sections.filter((s) => !s.needsPush) }));
}

/** Hide sections not matching `query` (label or keywords); drops empty groups. */
export function filterNav(query: string, groups: SettingsNavGroup[] = SETTINGS_NAV): SettingsNavGroup[] {
  const needle = query.trim().toLowerCase();
  if (!needle) return groups;
  return groups
    .map((g) => ({
      ...g,
      sections: g.sections.filter((s) => `${s.label} ${s.keywords}`.toLowerCase().includes(needle)),
    }))
    .filter((g) => g.sections.length > 0);
}

const HASH_PREFIX = '#/settings';

/** `#/settings/quota` -> `quota`; `#/settings` -> default section; anything else -> null. */
export function parseSettingsHash(hash: string): SettingsSectionId | null {
  if (hash !== HASH_PREFIX && !hash.startsWith(`${HASH_PREFIX}/`)) return null;
  const id = hash.slice(HASH_PREFIX.length + 1);
  return isSectionId(id) ? id : DEFAULT_SECTION;
}

export function settingsHash(id: SettingsSectionId): string {
  return `${HASH_PREFIX}/${id}`;
}

/** Next/previous section in nav order (wraps); used for arrow-key navigation. */
export function stepSection(current: SettingsSectionId, delta: 1 | -1, sections = ALL_SECTIONS): SettingsSectionId {
  const index = sections.findIndex((s) => s.id === current);
  return sections[(index + delta + sections.length) % sections.length]!.id;
}
