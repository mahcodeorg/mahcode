import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it, vi } from 'vitest';
import type { ModelInfo } from '../../api/types';
import { MoreModelsList, MoreModelsRow } from './ModelPickerMore';

const SECONDARY: ModelInfo[] = [
  { id: 'claude-code/claude-opus-4-1', name: 'Claude Opus 4.1', provider: 'claude-code', status: 'discovered', isActive: false, secondary: true, contextWindowTokens: 200000 },
  { id: 'claude-code/claude-sonnet-4-0', name: 'Claude Sonnet 4', provider: 'claude-code', status: 'discovered', isActive: false, secondary: true },
];

describe('MoreModelsRow', () => {
  it('shows label, count and chevron without a check when selection is elsewhere', () => {
    const html = renderToStaticMarkup(
      <MoreModelsRow provider="claude-code" count={2} active={false} expanded={false} inline={false} onToggle={vi.fn()} />,
    );
    expect(html).toContain('More models');
    expect(html).toContain('>2<');
    expect(html).toContain('aria-label="More claude-code models (2)"');
    expect(html).toContain('lucide-chevron-right');
    expect(html).not.toContain('lucide-check');
  });

  it('indicates a selected secondary model', () => {
    const html = renderToStaticMarkup(
      <MoreModelsRow provider="claude-code" count={2} active={false} expanded={false} inline={false} selectedLabel="Claude Opus 4.1" onToggle={vi.fn()} />,
    );
    expect(html).toContain('lucide-check');
    expect(html).toContain('Claude Opus 4.1');
  });

  it('rotates the chevron when expanded inline', () => {
    const html = renderToStaticMarkup(
      <MoreModelsRow provider="claude-code" count={2} active expanded inline onToggle={vi.fn()} />,
    );
    expect(html).toContain('rotate-90');
  });
});

describe('MoreModelsList', () => {
  it('lists secondary models with ids, ctx and the selected check', () => {
    const html = renderToStaticMarkup(
      <MoreModelsList
        provider="claude-code"
        models={SECONDARY}
        activeIndex={1}
        idPrefix="x-fly"
        isSelected={(id) => id === 'claude-code/claude-opus-4-1'}
        onChoose={vi.fn()}
        onHover={vi.fn()}
      />,
    );
    expect(html).toContain('Claude Opus 4.1');
    expect(html).toContain('claude-code/claude-sonnet-4-0');
    expect(html).toContain('ctx');
    expect(html).toContain('id="x-fly-1" type="button" role="option" aria-selected="false" data-active="true"');
    expect(html.match(/lucide-check/g)?.length).toBe(1);
  });
});
