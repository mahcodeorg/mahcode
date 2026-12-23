import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it, vi } from 'vitest';
import { DEFAULT_QUOTA_WARMUP_SETTINGS } from '../../../api/quotaWarmupTypes';
import type { ModelInfo } from '../../../api/types';
import { DEFAULT_UI_PREFS } from '../../../api/uiState';
import { QuotaSection, QuotaTab } from './QuotaTab';

const noop = () => {};

const MODELS: ModelInfo[] = [
  { id: 'antigravity/default', provider: 'antigravity', name: 'Antigravity (Default)', status: 'discovered', isActive: false },
  { id: 'antigravity/gemini-4-neon-low', provider: 'antigravity', name: 'Gemini 4 Neon (Low)', status: 'discovered', isActive: false },
  { id: 'openai/gpt-4o-mini', provider: 'openai', name: 'GPT-4o mini', status: 'configured', isActive: true },
];

describe('QuotaSection', () => {
  it('renders disabled default with Saved button and switch off', () => {
    const html = renderToStaticMarkup(
      <QuotaSection
        draft={DEFAULT_QUOTA_WARMUP_SETTINGS}
        models={MODELS}
        loading={false}
        saving={false}
        dirty={false}
        error={null}
        onChange={noop}
        onSave={noop}
      />,
    );

    expect(html).toContain('Weekly quota warm-up');
    expect(html).toContain('Warm up after weekly reset');
    expect(html).toContain('Saved');
    expect(html).toContain('Warm-up model');
    expect(html).toContain('aria-checked="false"');
    expect(html).not.toContain('Clear');
  });

  it('shows dirty save, error and the selected Antigravity model', () => {
    const draft = { enabled: true, model: 'antigravity/gemini-4-neon-low' };
    const html = renderToStaticMarkup(
      <QuotaSection
        draft={draft}
        models={MODELS}
        loading={false}
        saving={false}
        dirty
        error="warm-up model must be an Antigravity model"
        onChange={noop}
        onSave={noop}
      />,
    );

    expect(html).toContain('aria-checked="true"');
    expect(html).toContain('Gemini 4 Neon');
    expect(html).toContain('Clear');
    expect(html).toContain('Save changes');
    expect(html).toContain('warm-up model must be an Antigravity model');
  });

  it('disables Clear and controls while saving', () => {
    const draft = { enabled: true, model: 'antigravity/gemini-4-neon-low' };
    const html = renderToStaticMarkup(
      <QuotaSection
        draft={draft}
        models={MODELS}
        loading={false}
        saving
        dirty
        error={null}
        onChange={noop}
        onSave={noop}
      />,
    );

    expect(html).toMatch(/disabled=""[^>]*>Clear</);
  });
});

describe('QuotaTab', () => {
  it('renders UsageSettings at the top above Weekly quota warm-up', () => {
    const html = renderToStaticMarkup(
      <QuotaTab
        models={MODELS}
        ui={{ prefs: DEFAULT_UI_PREFS, update: vi.fn() }}
        usageProviders={[
          { id: 'claude', label: 'Claude', status: 'ok' },
          { id: 'codex', label: 'Codex', status: 'ok' },
        ]}
      />,
    );

    expect(html).toContain('Usage panel');
    expect(html).toContain('Default mode');
    expect(html).toContain('Weekly quota warm-up');
    expect(html.indexOf('Usage panel')).toBeLessThan(html.indexOf('Weekly quota warm-up'));
  });
});
