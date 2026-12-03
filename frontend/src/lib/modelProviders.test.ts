import { describe, expect, it } from 'vitest';
import type { ModelInfo } from '../api/types';
import {
  FAVORITES_PANEL,
  baseModelId,
  buildProviderEntries,
  favoriteModels,
  formatContextWindow,
  initialPanel,
  providerKey,
  providerLabel,
  providerModels,
  searchModelGroups,
} from './modelProviders';

const m = (id: string, extra: Partial<ModelInfo> = {}): ModelInfo => ({
  id,
  name: id.split('/')[1] ?? id,
  provider: id.split('/')[0] ?? '',
  status: 'discovered',
  isActive: false,
  ...extra,
});

const MODELS = [
  m('wirellm/smart', { name: 'WireLLM Smart' }),
  m('codex/gpt-5-high', { name: 'GPT-5' }),
  m('claude-code/opus', { name: 'Claude Opus' }),
  m('claude-code/claude-opus-4-1', { name: 'Claude Opus 4.1', secondary: true }),
  m('opencode-go/glm-5.2', { name: 'GLM-5.2' }),
  m('agy/gemini-4-hydrogen-medium', { name: 'Gemini 4 Hydrogen', provider: 'agy' }),
  m('anthropic/claude-sonnet-5', { name: 'Claude Sonnet 5' }),
];

describe('provider keys and labels', () => {
  it('normalises aliases and falls back to the id prefix', () => {
    expect(providerKey({ id: 'agy/x', provider: 'agy' })).toBe('antigravity');
    expect(providerKey({ id: 'claude-cli/x', provider: '' })).toBe('claude-code');
    expect(providerKey({ id: 'plain', provider: '' })).toBe('other');
  });

  it('uses human labels with a title-case fallback', () => {
    expect(providerLabel('claude-code')).toBe('Claude Code');
    expect(providerLabel('opencode-go')).toBe('OpenCode Go');
    expect(providerLabel('openrouter')).toBe('OpenRouter');
    expect(providerLabel('my-local_box')).toBe('My Local Box');
    expect(providerLabel(FAVORITES_PANEL)).toBe('Favorites');
  });

  it('strips effort suffixes for base ids and formats context windows', () => {
    expect(baseModelId('codex/gpt-5-high')).toBe('codex/gpt-5');
    expect(baseModelId('wirellm/smart')).toBe('wirellm/smart');
    expect(formatContextWindow(1_000_000)).toBe('1M');
    expect(formatContextWindow(1_500_000)).toBe('1.5M');
    expect(formatContextWindow(200_000)).toBe('200k');
  });
});

describe('buildProviderEntries', () => {
  it('lists Favorites first, then engines, then providers by label, with counts', () => {
    const entries = buildProviderEntries(MODELS, ['codex/gpt-5', 'missing/model']);
    expect(entries.map((e) => e.key)).toEqual([FAVORITES_PANEL, 'claude-code', 'antigravity', 'codex', 'anthropic', 'opencode-go', 'wirellm']);
    expect(entries[0]).toEqual({ key: FAVORITES_PANEL, label: 'Favorites', count: 1 });
    expect(entries.find((e) => e.key === 'claude-code')?.count).toBe(2);
  });

  it('omits Favorites when favorites are unavailable', () => {
    expect(buildProviderEntries(MODELS, null)[0]?.key).toBe('claude-code');
  });
});

describe('panel contents', () => {
  it('matches favorites by base id in pin order', () => {
    expect(favoriteModels(MODELS, ['wirellm/smart', 'codex/gpt-5-low']).map((x) => x.id)).toEqual(['wirellm/smart', 'codex/gpt-5-high']);
  });

  it('splits a provider into current and older versions', () => {
    const { primary, older } = providerModels(MODELS, 'claude-code');
    expect(primary.map((x) => x.id)).toEqual(['claude-code/opus']);
    expect(older.map((x) => x.id)).toEqual(['claude-code/claude-opus-4-1']);
  });

  it('searches across all providers (including older versions), grouped by provider', () => {
    const groups = searchModelGroups(MODELS, 'opus');
    expect(groups.map((g) => g.key)).toEqual(['claude-code']);
    expect(groups[0]?.models.map((x) => x.id)).toContain('claude-code/claude-opus-4-1');
    const claude = searchModelGroups(MODELS, 'claude');
    expect(claude.map((g) => g.label)).toEqual(expect.arrayContaining(['Claude Code', 'Anthropic']));
    expect(searchModelGroups(MODELS, 'hydrogen')[0]?.label).toBe('Antigravity');
    expect(searchModelGroups(MODELS, '  ')).toEqual([]);
  });
});

describe('initialPanel', () => {
  const entries = buildProviderEntries(MODELS, ['wirellm/smart']);

  it('opens on the current model provider', () => {
    expect(initialPanel('codex/gpt-5-low', MODELS, entries)).toBe('codex');
    expect(initialPanel('claude-code/claude-opus-4-1', MODELS, entries)).toBe('claude-code');
  });

  it('opens on Favorites without a current model when there are favorites', () => {
    expect(initialPanel(null, MODELS, entries)).toBe(FAVORITES_PANEL);
    expect(initialPanel(null, MODELS, buildProviderEntries(MODELS, []))).toBe('claude-code');
  });
});
