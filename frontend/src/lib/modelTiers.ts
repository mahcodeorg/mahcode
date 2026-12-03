import type { ModelInfo } from '../api/types';
import { parseModelEffort, scoreModelMatch } from './models';

/** Groups models by provider; with a query, keeps only matches ranked best-first. */
export function groupModels(models: ModelInfo[], query: string): [string, ModelInfo[]][] {
  const trimmed = query.trim();
  if (!trimmed) {
    const groups = new Map<string, ModelInfo[]>();
    for (const model of models) {
      const key = model.provider || 'other';
      const list = groups.get(key);
      if (list) list.push(model);
      else groups.set(key, [model]);
    }
    return [...groups.entries()].sort(([a], [b]) => a.localeCompare(b));
  }

  const scored = new Map<string, { model: ModelInfo; score: number }[]>();
  for (const model of models) {
    const score = scoreModelMatch(model, trimmed);
    if (score <= 0) continue;
    const key = model.provider || 'other';
    const list = scored.get(key);
    if (list) list.push({ model, score });
    else scored.set(key, [{ model, score }]);
  }

  return [...scored.entries()]
    .map(([provider, items]) => {
      items.sort((a, b) => b.score - a.score || a.model.name.localeCompare(b.model.name));
      return { provider, top: items[0]?.score ?? 0, models: items.map((i) => i.model) };
    })
    .sort((a, b) => b.top - a.top || a.provider.localeCompare(b.provider))
    .map(({ provider, models: list }) => [provider, list]);
}

/** Splits a provider group into top (primary) models and older/pinned (secondary) ones. */
export function splitModelTiers(models: ModelInfo[]): { primary: ModelInfo[]; secondary: ModelInfo[] } {
  const primary: ModelInfo[] = [];
  const secondary: ModelInfo[] = [];
  for (const model of models) (model.secondary ? secondary : primary).push(model);
  return { primary, secondary };
}

/** True when `modelId` is the current `value`, comparing base ids so effort variants match. */
export function isSameBaseModel(value: string | null, modelId: string): boolean {
  if (!value) return false;
  if (modelId === value) return true;
  const currentBase = parseModelEffort(value).baseId;
  const targetBase = parseModelEffort(modelId).baseId;
  return Boolean(currentBase && targetBase && currentBase === targetBase);
}
