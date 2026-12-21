import { describe, expect, it } from 'vitest';
import { GAUGE_FILL, middleTruncate, modelFamily, statusPillClass } from './sessionCardStyle';
import { contextGauge } from './sessionCardStats';

describe('modelFamily', () => {
  it.each([
    ['anthropic/claude-opus-5-5', 'claude'],
    ['claude-sonnet-5-5', 'claude'],
    ['google/gemini-3-pro', 'gemini'],
    ['antigravity/gemini-3-pro', 'gemini'],
    ['openai/gpt-5', 'openai'],
    ['gpt-4o', 'openai'],
    ['openai/o3-mini', 'openai'],
    ['deepseek/deepseek-v4', 'deepseek'],
    ['zai/glm-5', 'other'],
    ['qwen3-coder', 'other'],
    ['something-else', 'neutral'],
  ])('%s -> %s', (id, family) => {
    expect(modelFamily(id)).toBe(family);
  });
  it('is neutral without a model', () => {
    expect(modelFamily(null)).toBe('neutral');
    expect(modelFamily(undefined)).toBe('neutral');
  });
});

describe('gauge colours', () => {
  it('uses purple, amber at 70% and red at 90%', () => {
    const fill = (used: number) => GAUGE_FILL[contextGauge(used, 100).level];
    expect(fill(69)).toBe('bg-accent');
    expect(fill(70)).toBe('bg-warn');
    expect(fill(89)).toBe('bg-warn');
    expect(fill(90)).toBe('bg-danger');
  });
});

describe('statusPillClass', () => {
  it('colours running, failed and completed', () => {
    expect(statusPillClass('running')).toContain('accent');
    expect(statusPillClass('faulted')).toContain('danger');
    expect(statusPillClass('completed')).toContain('success');
    expect(statusPillClass('idle')).toContain('muted');
  });
});

describe('middleTruncate', () => {
  it('keeps short text and ellipsizes the middle of long paths', () => {
    expect(middleTruncate('/home/nc', 30)).toBe('/home/nc');
    const out = middleTruncate('/home/nc/work/mahcode/frontend/src/components', 30);
    expect(out).toHaveLength(30);
    expect(out.startsWith('/home')).toBe(true);
    expect(out.endsWith('components')).toBe(true);
    expect(out).toContain('…');
  });
});
