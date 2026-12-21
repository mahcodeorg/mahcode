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
/** Catalog entry for a (possibly effort-suffixed) model id, matched by base id. */
export function findModelInfo(models: readonly ModelInfo[], model: string | null | undefined): ModelInfo | undefined {
  if (!model) return undefined;
  const base = parseModelEffort(model).baseId;
  return models.find((m) => m.id === model || m.id === base || parseModelEffort(m.id).baseId === base);
}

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

const SEP_STRIP_RE = /[-_./:\s()]+/g;
const BOUNDARY_PREV_RE = /[-_./:\s(]/;

function isWordBoundary(raw: string, index: number): boolean {
  if (index === 0) return true;
  const prev = raw[index - 1] ?? '';
  const curr = raw[index] ?? '';
  if (BOUNDARY_PREV_RE.test(prev)) return true;
  if (prev >= 'a' && prev <= 'z' && curr >= 'A' && curr <= 'Z') return true;
  const prevDigit = prev >= '0' && prev <= '9';
  const currDigit = curr >= '0' && curr <= '9';
  return prevDigit !== currDigit;
}

function fuzzyFieldScore(token: string, rawField: string, allowSubsequence = true): number {
  const field = rawField.toLowerCase();
  if (!token || !field) return 0;

  if (field === token) return 1000;
  if (field.startsWith(token)) return 850 - Math.min(100, (field.length - token.length) * 0.5);

  const subIdx = field.indexOf(token);
  if (subIdx !== -1) {
    return isWordBoundary(rawField, subIdx) ? 700 - subIdx * 2 : 550 - subIdx * 2;
  }

  const normToken = token.replace(SEP_STRIP_RE, '');
  const normField = field.replace(SEP_STRIP_RE, '');
  if (!normToken) return 0;
  const normIdx = normField.indexOf(normToken);
  if (normIdx !== -1) {
    return normIdx === 0 ? 500 : 420 - normIdx * 2;
  }

  if (!allowSubsequence) return 0;

  // Subsequence fuzzy match starting at each occurrence of the first char
  const firstChar = normToken[0]!;
  let best = 0;
  for (let start = field.indexOf(firstChar); start !== -1; start = field.indexOf(firstChar, start + 1)) {
    let ti = 0;
    let prevMatch = -2;
    let lastMatch = start;
    let boundaries = 0;
    let consecutives = 0;
    let score = 0;

    for (let fi = start; fi < field.length && ti < normToken.length; fi++) {
      if (field[fi] !== normToken[ti]) continue;
      score += 12;
      if (isWordBoundary(rawField, fi)) {
        boundaries++;
        score += 24;
      }
      if (fi === prevMatch + 1) {
        consecutives++;
        score += 22;
      } else if (prevMatch >= 0) {
        score -= Math.min(12, (fi - prevMatch - 1) * 2);
      }
      prevMatch = fi;
      lastMatch = fi;
      ti++;
    }

    if (ti !== normToken.length) continue;
    const span = lastMatch - start + 1;
    if (span > normToken.length * 4 + 4) continue;
    if (normToken.length >= 3 && consecutives === 0 && boundaries < 2) continue;
    const adjusted = Math.max(1, score - Math.min(30, start));
    if (adjusted > best) best = adjusted;
  }

  return best;
}

/**
 * Scores how well `model` matches `query` (0 = no match).
 * Supports multi-token queries, separator-insensitive matches (`glm52` -> `GLM-5.2`),
 * acronyms (`dsv4` -> `DeepSeek V4`), and typo-tolerant fuzzy subsequences.
 */
export function scoreModelMatch(model: ModelInfo, query: string): number {
  const trimmed = query.trim().toLowerCase();
  if (!trimmed) return 1;

  const tokens = trimmed.split(/\s+/).filter(Boolean);
  if (tokens.length === 0) return 1;

  const slash = model.id.indexOf('/');
  const shortId = slash !== -1 ? model.id.slice(slash + 1) : model.id;
  const fields: [string, number, boolean][] = [
    [model.name, 1.2, true],
    [shortId, 1.1, true],
    // Never fuzzy-subsequence across the `provider/model` slash boundary.
    [model.id, 1.0, slash === -1],
    [model.provider || 'other', 0.9, true],
  ];

  let total = 0;
  for (const token of tokens) {
    let tokenBest = 0;
    for (const [raw, weight, allowSubsequence] of fields) {
      const s = fuzzyFieldScore(token, raw, allowSubsequence) * weight;
      if (s > tokenBest) tokenBest = s;
    }
    if (tokenBest <= 0) return 0;
    total += tokenBest;
  }

  if (tokens.length > 1) {
    const normQuery = trimmed.replace(SEP_STRIP_RE, '');
    if (
      model.name.toLowerCase().includes(trimmed) ||
      shortId.toLowerCase().includes(trimmed) ||
      (normQuery && model.name.toLowerCase().replace(SEP_STRIP_RE, '').includes(normQuery))
    ) {
      total += 150;
    }
  }

  return total + (model.isActive ? 5 : 0);
}

/**
 * Short, engine-specific label for an effort. The top tier is called "Max" by
 * engines that advertise `max` (Claude) and "X-High" by those using `xhigh`
 * (Codex / OpenAI), instead of the combined "Max / X-High".
 */
export function effortLabel(effort: ReasoningEffort, modelId: string | null | undefined, models: ModelInfo[]): string {
  if (effort === 'low') return 'Low';
  if (effort === 'medium') return 'Medium';
  if (effort === 'high') return 'High';
  const raw = /[-:#](xhigh|max)$/i.exec(modelId ?? '')?.[1]?.toLowerCase();
  if (raw === 'max') return 'Max';
  if (raw === 'xhigh') return 'X-High';
  const { baseId } = parseModelEffort(modelId);
  const target = models.find((m) => m.id === modelId || m.id === baseId || parseModelEffort(m.id).baseId === baseId);
  const advertised = target?.reasoningEfforts?.map((e) => e.toLowerCase()) ?? [];
  if (advertised.includes('max')) return 'Max';
  if (advertised.includes('xhigh')) return 'X-High';
  return /claude/i.test(modelId ?? '') ? 'Max' : 'X-High';
}

/** True when the record's persisted model differs from the model about to be used. */
export function modelNeedsPersist(recordModel: string | null | undefined, model: string | null | undefined): boolean {
  return Boolean(model) && (recordModel ?? null) !== model;
}
