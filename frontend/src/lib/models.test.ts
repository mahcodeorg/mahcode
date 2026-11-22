import { describe, expect, it } from 'vitest';
import type { ModelInfo } from '../api/types';
import {
  cleanModelName,
  deduplicateModels,
  getAvailableEfforts,
  parseModelEffort,
  resolveModelForEffort,
  scoreModelMatch,
} from './models';

const MOCK_MODELS: ModelInfo[] = [
  { id: 'antigravity/gemini-3.8-flash-low', name: 'Gemini 3.8 Flash (Low)', provider: 'antigravity', status: 'discovered', isActive: false },
  { id: 'antigravity/gemini-3.8-flash-medium', name: 'Gemini 3.8 Flash (Medium)', provider: 'antigravity', status: 'discovered', isActive: false },
  { id: 'antigravity/gemini-3.8-flash-high', name: 'Gemini 3.8 Flash (High)', provider: 'antigravity', status: 'discovered', isActive: false },
  { id: 'antigravity/claude-sonnet-5-5-high', name: 'Claude Sonnet 5.5 (High)', provider: 'antigravity', status: 'discovered', isActive: false },
  { id: 'antigravity/claude-sonnet-5-5-low', name: 'Claude Sonnet 5.5 (Low)', provider: 'antigravity', status: 'discovered', isActive: false },
  { id: 'wirellm/smart', name: 'WireLLM Smart (550B Ultra Head)', provider: 'wirellm', status: 'configured', isActive: true },
];

describe('models reasoning helpers', () => {
  it('parses base ID and reasoning effort from hyphen and colon patterns', () => {
    expect(parseModelEffort('antigravity/gemini-3.8-flash-high')).toEqual({
      baseId: 'antigravity/gemini-3.8-flash',
      effort: 'high',
    });
    expect(parseModelEffort('antigravity/gemini-3.8-flash:low')).toEqual({
      baseId: 'antigravity/gemini-3.8-flash',
      effort: 'low',
    });
    expect(parseModelEffort('opencode-go/deepseek-v4.1-flash#high')).toEqual({
      baseId: 'opencode-go/deepseek-v4.1-flash',
      effort: 'high',
    });
    expect(parseModelEffort('wirellm/smart')).toEqual({
      baseId: 'wirellm/smart',
      effort: null,
    });
  });

  it('cleans model names by removing effort label in parentheses', () => {
    expect(cleanModelName('Gemini 3.8 Flash (High)')).toBe('Gemini 3.8 Flash');
    expect(cleanModelName('Claude Sonnet 5.5 (Medium)')).toBe('Claude Sonnet 5.5');
    expect(cleanModelName('DeepSeek V4.1 Flash #high')).toBe('DeepSeek V4.1 Flash');
    expect(cleanModelName('DeepSeek V4.1 Flash:low')).toBe('DeepSeek V4.1 Flash');
    expect(cleanModelName('WireLLM Smart (550B Ultra Head)')).toBe('WireLLM Smart (550B Ultra Head)');
  });

  it('deduplicates variants in model catalog list', () => {
    const deduped = deduplicateModels(MOCK_MODELS);
    expect(deduped.length).toBe(3); // gemini flash, claude sonnet, wirellm smart
    const names = deduped.map((m) => m.name);
    expect(names).toContain('Gemini 3.8 Flash');
    expect(names).toContain('Claude Sonnet 5.5');
    expect(names).toContain('WireLLM Smart (550B Ultra Head)');
  });

  it('finds all available reasoning efforts for a model', () => {
    const efforts = getAvailableEfforts('antigravity/gemini-3.8-flash-high', MOCK_MODELS);
    expect(efforts).toEqual(['low', 'medium', 'high']);

    const claudeEfforts = getAvailableEfforts('antigravity/claude-sonnet-5-5-low', MOCK_MODELS);
    expect(claudeEfforts).toEqual(['low', 'high']);

    const dynamicModel: ModelInfo[] = [
      {
        id: 'opencode-go/deepseek-v4.1-flash',
        name: 'DeepSeek V4.1 Flash',
        provider: 'opencode-go',
        status: 'discovered',
        isActive: false,
        reasoning: true,
        reasoningEfforts: ['low', 'high', 'max'],
      },
    ];
    const dynamicEfforts = getAvailableEfforts('opencode-go/deepseek-v4.1-flash', dynamicModel);
    expect(dynamicEfforts).toEqual(['low', 'high', 'xhigh']);

    const wirellmEfforts = getAvailableEfforts('wirellm/smart', MOCK_MODELS);
    expect(wirellmEfforts).toEqual([]);
  });

  it('resolves model ID when switching reasoning effort', () => {
    const high = resolveModelForEffort('antigravity/gemini-3.8-flash-low', 'high', MOCK_MODELS);
    expect(high).toBe('antigravity/gemini-3.8-flash-high');

    const med = resolveModelForEffort('antigravity/gemini-3.8-flash-high', 'medium', MOCK_MODELS);
    expect(med).toBe('antigravity/gemini-3.8-flash-medium');

    const dynamicModel: ModelInfo[] = [
      {
        id: 'opencode-go/deepseek-v4.1-flash',
        name: 'DeepSeek V4.1 Flash',
        provider: 'opencode-go',
        status: 'discovered',
        isActive: false,
        reasoning: true,
        reasoningEfforts: ['low', 'high'],
      },
    ];
    const resolvedHash = resolveModelForEffort('opencode-go/deepseek-v4.1-flash', 'high', dynamicModel);
    expect(resolvedHash).toBe('opencode-go/deepseek-v4.1-flash#high');
  });
});

describe('scoreModelMatch', () => {
  const glm: ModelInfo = { id: 'opencode-go/glm-5.2', name: 'GLM-5.2', provider: 'opencode-go', status: 'discovered', isActive: false };
  const deepseek: ModelInfo = { id: 'opencode-go/deepseek-v4.1-flash-1017', name: 'DeepSeek V4.1 Flash 1017', provider: 'opencode-go', status: 'discovered', isActive: false };
  const opus: ModelInfo = { id: 'claude-code/claude-opus-4-5', name: 'Claude Opus 4.5', provider: 'claude-code', status: 'discovered', isActive: false };
  const plus: ModelInfo = { id: 'opencode-go/deepseek-v4-plus', name: 'DeepSeek V4 Plus', provider: 'opencode-go', status: 'discovered', isActive: false };

  it('matches separator-stripped queries and multi-word tokens', () => {
    expect(scoreModelMatch(glm, 'glm52')).toBeGreaterThan(0);
    expect(scoreModelMatch(glm, 'glm 5.2')).toBeGreaterThan(0);
    expect(scoreModelMatch(deepseek, 'open flash')).toBeGreaterThan(0);
  });

  it('matches acronyms and typo-tolerant fuzzy subsequences', () => {
    expect(scoreModelMatch(deepseek, 'dsv4')).toBeGreaterThan(0);
    expect(scoreModelMatch(opus, 'opsu')).toBe(0);
    expect(scoreModelMatch(opus, 'claud ops')).toBeGreaterThan(0);
  });

  it('does not falsely match across provider and unrelated model names', () => {
    expect(scoreModelMatch(plus, 'opus')).toBe(0);
    expect(scoreModelMatch(opus, 'opus')).toBeGreaterThan(scoreModelMatch(glm, 'opus'));
  });
});

describe('effortLabel / modelNeedsPersist', () => {
  it('uses the engine-specific short name for the top tier, never the combined label', async () => {
    const { effortLabel } = await import('./models');
    expect(effortLabel('xhigh', 'codex/gpt-5.5#xhigh', [])).toBe('X-High');
    expect(effortLabel('xhigh', 'claude-code/opus#max', [])).toBe('Max');
    expect(effortLabel('xhigh', 'claude-code/opus', [])).toBe('Max');
    expect(effortLabel('xhigh', 'codex/gpt-5.5', [{ id: 'codex/gpt-5.5', reasoningEfforts: ['low', 'xhigh'] } as ModelInfo])).toBe('X-High');
    expect(effortLabel('xhigh', 'x/y', [{ id: 'x/y', reasoningEfforts: ['max'] } as ModelInfo])).toBe('Max');
    expect(effortLabel('high', 'codex/gpt-5.5', [])).toBe('High');
    for (const e of ['low', 'medium', 'high', 'xhigh'] as const) {
      expect(effortLabel(e, 'codex/gpt-5.5', [])).not.toContain('/');
    }
  });

  it('persists the effective model only when the record differs', async () => {
    const { modelNeedsPersist } = await import('./models');
    expect(modelNeedsPersist(null, 'codex/gpt-5.5')).toBe(true);
    expect(modelNeedsPersist('codex/gpt-5.5', 'codex/gpt-5.5')).toBe(false);
    expect(modelNeedsPersist('codex/gpt-5.5', null)).toBe(false);
  });
});
