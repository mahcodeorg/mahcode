import type { ModelInfo } from '../api/types';

export type ReasoningEffort = 'low' | 'medium' | 'high' | 'xhigh';

export const REASONING_EFFORTS: { id: ReasoningEffort; label: string; iconLabel: string }[] = [
  { id: 'low', label: 'Low effort', iconLabel: 'Low' },
  { id: 'medium', label: 'Medium effort', iconLabel: 'Medium' },
  { id: 'high', label: 'High effort', iconLabel: 'High' },
  { id: 'xhigh', label: 'Max / X-High', iconLabel: 'Max' },
];

const EFFORT_SUFFIX_RE = /[-:#](low|medium|high|xhigh|max)$/i;
const EFFORT_NAME_RE = /\s*\((Low|Medium|High|XHigh|Max)\)$/i;

export function parseModelEffort(modelId: string | null | undefined): {
  baseId: string;
  effort: ReasoningEffort | null;
} {
  if (!modelId) return { baseId: '', effort: null };
  const match = EFFORT_SUFFIX_RE.exec(modelId);
  if (!match) return { baseId: modelId, effort: null };
  const raw = match[1]?.toLowerCase();
  if (!raw) return { baseId: modelId, effort: null };
  const effort: ReasoningEffort = raw === 'max' ? 'xhigh' : (raw as ReasoningEffort);
  const baseId = modelId.slice(0, match.index);
  return { baseId, effort };
}

export function cleanModelName(name: string): string {
  return name
    .replace(/\s*[#:-](low|medium|high|xhigh|max)$/i, '')
    .replace(EFFORT_NAME_RE, '')
    .trim();
}

/**
 * Deduplicates models in the selector list by grouping reasoning effort variants
 * under their clean base model.
 */
export function deduplicateModels(models: ModelInfo[]): ModelInfo[] {
  const seenBase = new Map<string, ModelInfo>();

  for (const model of models) {
    const { baseId, effort } = parseModelEffort(model.id);
    const key = baseId || model.id;

    if (!seenBase.has(key)) {
      seenBase.set(key, {
        ...model,
        id: model.id, // keeps current selected variant or first
        name: effort ? cleanModelName(model.name) : model.name,
      });
    } else if (effort === 'medium' || effort === 'high') {
      // Prefer medium or high as the default variant representation
      const existing = seenBase.get(key)!;
      seenBase.set(key, {
        ...existing,
        id: model.id,
      });
    }
  }

  return Array.from(seenBase.values());
}

/** Returns available reasoning efforts for the specified model or base ID. */
export function getAvailableEfforts(modelId: string | null | undefined, models: ModelInfo[]): ReasoningEffort[] {
  if (!modelId) return [];
  const { baseId } = parseModelEffort(modelId);
  const targetModel = models.find(
    (m) => m.id === modelId || m.id === baseId || parseModelEffort(m.id).baseId === baseId,
  );

  if (targetModel?.reasoningEfforts && targetModel.reasoningEfforts.length > 0) {
    const valid: ReasoningEffort[] = [];
    for (const raw of targetModel.reasoningEfforts) {
      const lower = raw.toLowerCase();
      if (lower === 'low' || lower === 'medium' || lower === 'high' || lower === 'xhigh' || lower === 'max') {
        const effort: ReasoningEffort = lower === 'max' ? 'xhigh' : (lower as ReasoningEffort);
        if (!valid.includes(effort)) valid.push(effort);
      }
    }
    if (valid.length > 0) {
      const order: Record<ReasoningEffort, number> = { low: 0, medium: 1, high: 2, xhigh: 3 };
      return valid.sort((a, b) => order[a] - order[b]);
    }
  }

  if (targetModel?.reasoning) {
    return ['low', 'medium', 'high', 'xhigh'];
  }

  const efforts = new Set<ReasoningEffort>();
  for (const model of models) {
    const parsed = parseModelEffort(model.id);
    if (parsed.baseId === baseId && parsed.effort) {
      efforts.add(parsed.effort);
    }
  }

  if (efforts.size > 0) {
    const order: Record<ReasoningEffort, number> = { low: 0, medium: 1, high: 2, xhigh: 3 };
    return Array.from(efforts).sort((a, b) => order[a] - order[b]);
  }

  // Fallback for known reasoning model families if remote catalog is cold/stale
  const lower = (baseId || modelId).toLowerCase();
  if (lower.includes('glm-5.3') || lower.includes('deepseek-v4') || lower.includes('kimi-k3')) {
    return ['low', 'high', 'xhigh'];
  }
  if (lower.includes('gemini-3.8') || lower.includes('gemini-4')) {
    return ['low', 'medium', 'high'];
  }
  if (
    lower.includes('claude-haiku-5-5') ||
    lower.includes('grok-4.7') ||
    lower.includes('beam-free') ||
    lower.includes('reasoner') ||
    lower.includes('thinking')
  ) {
    return ['low', 'medium', 'high', 'xhigh'];
  }

  return [];
}

/** Switches the reasoning effort for the current model. */
export function resolveModelForEffort(
  currentModelId: string | null | undefined,
  targetEffort: ReasoningEffort,
  models: ModelInfo[],
): string {
  if (!currentModelId) return '';
  const { baseId } = parseModelEffort(currentModelId);

  // Look for existing model in catalog matching this base and target effort
  const match = models.find((m) => {
    const parsed = parseModelEffort(m.id);
    return parsed.baseId === baseId && parsed.effort === targetEffort;
  });

  if (match) return match.id;

  const targetModel = models.find(
    (m) => m.id === currentModelId || m.id === baseId || parseModelEffort(m.id).baseId === baseId,
  );
  const rawEffort =
    targetEffort === 'xhigh' && targetModel?.reasoningEfforts?.some((e) => e.toLowerCase() === 'max')
      ? 'max'
      : targetEffort;

  const hasHyphenVariant = models.some((m) => {
    const parsed = parseModelEffort(m.id);
    return parsed.baseId === baseId && m.id.endsWith(`-${parsed.effort}`);
  });
  if (hasHyphenVariant) {
    return `${baseId}-${rawEffort}`;
  }

  // Fallback to synthesizing ID with hash
  return `${baseId}#${rawEffort}`;
}
