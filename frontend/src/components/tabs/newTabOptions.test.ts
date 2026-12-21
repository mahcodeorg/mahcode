import { describe, expect, it } from 'vitest';
import type { ModelInfo } from '../../api/types';
import { newTabOptions } from './newTabOptions';

const model = (id: string, provider: string, isActive = false): ModelInfo => ({ id, provider, name: id, status: 'configured', isActive });

describe('newTabOptions', () => {
  it('lists terminal, a default session and each engine in the catalog', () => {
    const models = [
      model('deepseek/v4', 'deepseek-official', true),
      model('antigravity/gemini-high', 'antigravity'),
      model('antigravity/default', 'antigravity'),
      model('claude-code/opus', 'claude-code'),
    ];
    const options = newTabOptions(models, true);
    expect(options.map((o) => o.label)).toEqual(['Terminal', 'Agent session', 'Claude Code', 'Antigravity']);
    const ag = options.find((o) => o.id === 'engine:antigravity');
    expect(ag && ag.kind === 'session' ? ag.model : null).toBe('antigravity/default');
  });

  it('omits the terminal when the pane has no project and engines that are not installed', () => {
    const options = newTabOptions([model('deepseek/v4', 'deepseek-official')], false);
    expect(options.map((o) => o.id)).toEqual(['session']);
  });
});
