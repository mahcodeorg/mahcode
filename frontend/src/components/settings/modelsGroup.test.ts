import { describe, expect, it } from 'vitest';
import type { ModelInfo } from '../../api/types';
import { filterModels, groupModelsByProvider } from './modelsGroup';

const m = (id: string, provider: string, status = 'configured'): ModelInfo => ({ id, name: id, provider, status, isActive: false });

describe('modelsGroup', () => {
  it('groups by provider and counts configured models', () => {
    const groups = groupModelsByProvider([m('b', 'openai'), m('a', 'openai', 'discovered'), m('c', 'anthropic')]);
    expect(groups.map((g) => g.provider)).toEqual(['anthropic', 'openai']);
    expect(groups[1]!.models.map((x) => x.id)).toEqual(['a', 'b']);
    expect(groups[1]!.configured).toBe(1);
  });

  it('filters by id, name or provider', () => {
    const list = [m('gpt-4o', 'openai'), m('sonnet', 'anthropic')];
    expect(filterModels(list, 'ANTH').map((x) => x.id)).toEqual(['sonnet']);
    expect(filterModels(list, '')).toHaveLength(2);
  });
});
