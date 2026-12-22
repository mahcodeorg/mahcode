// Pure model for the Settings module: nav groups, filtering and `#/settings/<section>` deep links.

export type SettingsSectionId =
  | 'general'
  | 'appearance'
  | 'keyboard'
  | 'models'
  | 'permissions'
  | 'memory'
  | 'automations'
  | 'mcp'
  | 'server'
  | 'devices'
  | 'quota'
  | 'about';

export interface SettingsSectionDef {
  id: SettingsSectionId;
  label: string;
  /** Extra words the nav filter matches on. */
  keywords: string;
}

export interface SettingsNavGroup {
  heading: string;
  sections: SettingsSectionDef[];
}

export const SETTINGS_NAV: SettingsNavGroup[] = [
  {
    heading: 'App',
    sections: [
      { id: 'general', label: 'General', keywords: 'composer send enter message status bar' },
      { id: 'appearance', label: 'Appearance', keywords: 'theme dark light text size font sidebar panel layout' },
      { id: 'keyboard', label: 'Keyboard', keywords: 'shortcuts keys hotkeys bindings' },
    ],
  },
  {
    heading: 'Agents',
    sections: [
      { id: 'models', label: 'Models & providers', keywords: 'llm provider api key context reasoning utility compact handoff summary' },
      { id: 'permissions', label: 'Permissions', keywords: 'approval access edits ask full' },
      { id: 'memory', label: 'Memory', keywords: 'reflection remember preferences facts' },
      { id: 'automations', label: 'Automations', keywords: 'schedule cron prompts' },
      { id: 'mcp', label: 'MCP servers', keywords: 'tools model context protocol' },
    ],
  },
  {
    heading: 'Daemon',
    sections: [
      { id: 'server', label: 'Server', keywords: 'daemon connection host machine switch' },
      { id: 'devices', label: 'Devices & relay', keywords: 'paired phone revoke relay' },
      { id: 'quota', label: 'Quota', keywords: 'usage limits warmup' },
    ],
  },
  { heading: 'About', sections: [{ id: 'about', label: 'About', keywords: 'version build host' }] },
];

export const DEFAULT_SECTION: SettingsSectionId = 'general';

export const ALL_SECTIONS: SettingsSectionDef[] = SETTINGS_NAV.flatMap((g) => g.sections);

export function isSectionId(value: string | null | undefined): value is SettingsSectionId {
  return ALL_SECTIONS.some((s) => s.id === value);
}

export function sectionLabel(id: SettingsSectionId): string {
  return ALL_SECTIONS.find((s) => s.id === id)?.label ?? id;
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

/** `#/settings/memory` -> `memory`; `#/settings` -> default section; anything else -> null. */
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
