import { describe, expect, it } from 'vitest';
import type { ModelInfo } from '../api/types';
import { isSameBaseModel, splitModelTiers } from './modelTiers';

const m = (id: string, secondary = false): ModelInfo => ({
  id,
  name: id.split('/')[1] ?? id,
  provider: id.split('/')[0] ?? 'other',
  status: 'discovered',
  isActive: false,
  ...(secondary ? { secondary: true } : {}),
});

const MODELS = [
  m('claude-code/opus'),
  m('claude-code/sonnet'),
  m('claude-code/claude-opus-4-1', true),
  m('claude-code/claude-sonnet-4-0', true),
  m('wirellm/smart'),
];

describe('splitModelTiers', () => {
  it('splits primary and secondary, treating absent flag as primary', () => {
    const { primary, secondary } = splitModelTiers(MODELS);
    expect(primary.map((x) => x.id)).toEqual(['claude-code/opus', 'claude-code/sonnet', 'wirellm/smart']);
    expect(secondary.map((x) => x.id)).toEqual(['claude-code/claude-opus-4-1', 'claude-code/claude-sonnet-4-0']);
  });
});

describe('isSameBaseModel', () => {
  it('matches effort variants of the same base model', () => {
    expect(isSameBaseModel('codex/gpt-5-high', 'codex/gpt-5-low')).toBe(true);
    expect(isSameBaseModel('codex/gpt-5', 'codex/gpt-5')).toBe(true);
    expect(isSameBaseModel('codex/gpt-5-high', 'codex/gpt-4-high')).toBe(false);
    expect(isSameBaseModel(null, 'codex/gpt-5')).toBe(false);
  });
});
