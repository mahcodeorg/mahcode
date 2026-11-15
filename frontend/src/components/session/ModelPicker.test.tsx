import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it, vi } from 'vitest';
import type { ModelInfo } from '../../api/types';
import { groupModels, ModelPicker, shortModelName } from './ModelPicker';

const TEST_MODELS: ModelInfo[] = [
  { id: 'antigravity/gemini-3.8-flash-high', name: 'Gemini 3.8 Flash (High)', provider: 'antigravity', status: 'discovered', isActive: false },
  { id: 'antigravity/gemini-3.8-flash-low', name: 'Gemini 3.8 Flash (Low)', provider: 'antigravity', status: 'discovered', isActive: false },
  { id: 'wirellm/smart', name: 'WireLLM Smart (550B Ultra Head)', provider: 'wirellm', status: 'configured', isActive: true },
];

describe('ModelPicker helpers', () => {
  it('deduplicates and groups models by provider', () => {
    const groups = groupModels(TEST_MODELS, '');
    expect(groups.length).toBe(2);
    expect(groups[0]?.[0]).toBe('antigravity');
    expect(groups[1]?.[0]).toBe('wirellm');
  });

  it('filters models by query', () => {
    const groups = groupModels(TEST_MODELS, 'wirellm');
    expect(groups.length).toBe(1);
    expect(groups[0]?.[0]).toBe('wirellm');
  });

  it('formats short model names', () => {
    expect(shortModelName('antigravity/gemini-3.8-flash-high', TEST_MODELS)).toBe('Gemini 3.8 Flash');
    expect(shortModelName('wirellm/smart', TEST_MODELS)).toBe('WireLLM Smart (550B Ultra Head)');
    expect(shortModelName(null, TEST_MODELS)).toBe('Default model');
  });

  it('renders trigger button with current model name and antigravity icon', () => {
    const onChange = vi.fn();
    const html = renderToStaticMarkup(
      <ModelPicker
        models={TEST_MODELS}
        value="antigravity/gemini-3.8-flash-high"
        onChange={onChange}
      />,
    );
    expect(html).toContain('Gemini 3.8 Flash');
    expect(html).toContain('aria-haspopup="listbox"');
  });
});
