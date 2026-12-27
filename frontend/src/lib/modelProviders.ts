import type { ModelInfo } from '../api/types';
import { parseModelEffort, scoreModelMatch } from './models';
import { splitModelTiers } from './modelTiers';

/** Left-panel key of the pinned favorites list. */
export const FAVORITES_PANEL = 'favorites';

/** Alternate catalogue prefixes that name the same provider. */
const PROVIDER_ALIASES: Record<string, string> = {
  agy: 'antigravity',
  'claude-cli': 'claude-code',
  'codex-cli': 'codex',
  google: 'gemini',
};

const PROVIDER_LABELS: Record<string, string> = {
  'claude-code': 'Claude Code',
  antigravity: 'Antigravity',
  codex: 'Codex',
  'opencode-go': 'OpenCode Go',
  'opencode-free': 'OpenCode Free',
  wirellm: 'WireLLM',
  anthropic: 'Anthropic',
  openai: 'OpenAI',
  openrouter: 'OpenRouter',
  gemini: 'Gemini',
  deepseek: 'DeepSeek',
  xai: 'xAI',
  groq: 'Groq',
  mistral: 'Mistral',
  ollama: 'Ollama',
  lmstudio: 'LM Studio',
  other: 'Other',
};

/** External CLI engines lead the provider list, in this order. */
const ENGINE_ORDER = ['claude-code', 'antigravity', 'codex'];

/** Normalised provider key of a model: its `provider`, else the id prefix. */
export function providerKey(model: Pick<ModelInfo, 'id' | 'provider'>): string {
  const slash = model.id.indexOf('/');
  const raw = (model.provider || (slash > 0 ? model.id.slice(0, slash) : '') || 'other').trim().toLowerCase();
  return PROVIDER_ALIASES[raw] ?? raw;
}

/** Human label for a provider key (`opencode-go` -> `OpenCode Go`). */
export function providerLabel(key: string): string {
  if (key === FAVORITES_PANEL) return 'Favorites';
  const known = PROVIDER_LABELS[key];
  if (known) return known;
  return key
    .split(/[-_\s]+/)
    .filter(Boolean)
    .map((part) => part.charAt(0).toUpperCase() + part.slice(1))
    .join(' ');
}

/** Model id without its reasoning-effort suffix; favorites are stored by this id. */
export function baseModelId(id: string): string {
  return parseModelEffort(id).baseId || id;
}

/** Compact context window label: `1M`, `200k`, `1.5M`. */
export function formatContextWindow(tokens: number): string {
  if (tokens >= 1_000_000) return `${(tokens / 1_000_000).toFixed(1).replace(/\.0$/, '')}M`;
  if (tokens >= 1000) return `${Math.round(tokens / 1000)}k`;
  return `${tokens}`;
}

export interface ProviderEntry {
  key: string;
  label: string;
  count: number;
  /** Installed but signed out: listed without models. */
  signedOut?: boolean;
}

/** Engines whose models cannot be chosen now. */
export interface UnusableEngines {
  signedOut: ReadonlySet<string>;
  notInstalled: ReadonlySet<string>;
}

/** The models that can be chosen: none of a signed-out or uninstalled engine. */
export function usableModels(models: ModelInfo[], unusable: UnusableEngines): ModelInfo[] {
  if (unusable.signedOut.size === 0 && unusable.notInstalled.size === 0) return models;
  return models.filter((model) => {
    const key = providerKey(model);
    return !unusable.signedOut.has(key) && !unusable.notInstalled.has(key);
  });
}

function compareProviders(a: string, b: string): number {
  const ra = ENGINE_ORDER.indexOf(a);
  const rb = ENGINE_ORDER.indexOf(b);
  if (ra !== -1 || rb !== -1) return (ra === -1 ? 99 : ra) - (rb === -1 ? 99 : rb);
  if (a === 'other' || b === 'other') return a === 'other' ? 1 : -1;
  return providerLabel(a).localeCompare(providerLabel(b));
}

/** Visible models matching `favoriteIds` (by base id), in favorites order. */
export function favoriteModels(models: ModelInfo[], favoriteIds: readonly string[]): ModelInfo[] {
  const byBase = new Map<string, ModelInfo>();
  for (const model of models) {
    const base = baseModelId(model.id);
    if (!byBase.has(base)) byBase.set(base, model);
  }
  const out: ModelInfo[] = [];
  for (const id of favoriteIds) {
    const model = byBase.get(baseModelId(id));
    if (model && !out.includes(model)) out.push(model);
  }
  return out;
}

/**
 * Left-panel entries: Favorites first (only when favorites are supported, i.e.
 * `favoriteIds` is non-null), then engines, then the remaining providers by label.
 */
export function buildProviderEntries(
  models: ModelInfo[],
  favoriteIds: readonly string[] | null,
  unusable?: UnusableEngines,
): ProviderEntry[] {
  const counts = new Map<string, number>();
  for (const model of models) {
    const key = providerKey(model);
    counts.set(key, (counts.get(key) ?? 0) + 1);
  }
  const providers = [...counts.keys()]
    .filter((key) => !unusable?.notInstalled.has(key))
    .sort(compareProviders)
    .map((key): ProviderEntry => {
      const entry = { key, label: providerLabel(key), count: counts.get(key) ?? 0 };
      return unusable?.signedOut.has(key) ? { ...entry, count: 0, signedOut: true } : entry;
    });
  if (favoriteIds === null) return providers;
  const usable = unusable ? usableModels(models, unusable) : models;
  return [{ key: FAVORITES_PANEL, label: 'Favorites', count: favoriteModels(usable, favoriteIds).length }, ...providers];
}

/** Models of one provider split into current and older ("secondary") versions. */
export function providerModels(models: ModelInfo[], key: string): { primary: ModelInfo[]; older: ModelInfo[] } {
  const { primary, secondary } = splitModelTiers(models.filter((model) => providerKey(model) === key));
  return { primary, older: secondary };
}

export interface ModelSearchGroup {
  key: string;
  label: string;
  models: ModelInfo[];
}

/** Matches across every provider, grouped by provider, best group and best match first. */
export function searchModelGroups(models: ModelInfo[], query: string): ModelSearchGroup[] {
  const trimmed = query.trim();
  if (!trimmed) return [];
  const scored = new Map<string, { model: ModelInfo; score: number }[]>();
  for (const model of models) {
    const key = providerKey(model);
    // Provider labels ("claude code") are searchable too.
    const score = Math.max(scoreModelMatch(model, trimmed), scoreModelMatch({ ...model, provider: providerLabel(key) }, trimmed));
    if (score <= 0) continue;
    const list = scored.get(key);
    if (list) list.push({ model, score });
    else scored.set(key, [{ model, score }]);
  }
  return [...scored.entries()]
    .map(([key, items]) => {
      items.sort((a, b) => b.score - a.score || a.model.name.localeCompare(b.model.name));
      return { key, top: items[0]?.score ?? 0, models: items.map((i) => i.model) };
    })
    .sort((a, b) => b.top - a.top || compareProviders(a.key, b.key))
    .map(({ key, models: list }) => ({ key, label: providerLabel(key), models: list }));
}

/**
 * Panel shown when the picker opens: the current model's provider; with no
 * current model, Favorites when there are any, else the first provider.
 */
export function initialPanel(value: string | null, models: ModelInfo[], entries: ProviderEntry[]): string {
  if (value) {
    const base = baseModelId(value);
    const current = models.find((model) => model.id === value || baseModelId(model.id) === base);
    const key = current ? providerKey(current) : providerKey({ id: value, provider: '' });
    if (entries.some((entry) => entry.key === key)) return key;
  }
  const favorites = entries.find((entry) => entry.key === FAVORITES_PANEL);
  if (favorites && favorites.count > 0) return FAVORITES_PANEL;
  const providers = entries.filter((entry) => entry.key !== FAVORITES_PANEL);
  return (providers.find((entry) => !entry.signedOut) ?? providers[0])?.key ?? FAVORITES_PANEL;
}
