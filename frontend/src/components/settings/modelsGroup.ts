import type { ModelInfo } from '../../api/types';

export interface ProviderGroup {
  provider: string;
  models: ModelInfo[];
  configured: number;
}

/** Group models by provider (sorted by name); `configured` counts models whose status is `configured`. */
export function groupModelsByProvider(models: ModelInfo[]): ProviderGroup[] {
  const map = new Map<string, ModelInfo[]>();
  for (const model of models) map.set(model.provider, [...(map.get(model.provider) ?? []), model]);
  return [...map.entries()]
    .map(([provider, list]) => ({
      provider,
      models: [...list].sort((a, b) => a.name.localeCompare(b.name)),
      configured: list.filter((m) => m.status === 'configured').length,
    }))
    .sort((a, b) => a.provider.localeCompare(b.provider));
}

export function filterModels(models: ModelInfo[], query: string): ModelInfo[] {
  const needle = query.trim().toLowerCase();
  if (!needle) return models;
  return models.filter((m) => `${m.id} ${m.name} ${m.provider}`.toLowerCase().includes(needle));
}
