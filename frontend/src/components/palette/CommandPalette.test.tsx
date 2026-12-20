import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';
import type { PaletteItem } from './CommandPalette';
import { CommandPalette, filterPaletteItems, fuzzyScore } from './CommandPalette';

const items: PaletteItem[] = [
  { id: 'w1', section: 'workspaces', label: 'EU Promo Checkout', detail: 'fix/eu-promo', onSelect: () => {} },
  { id: 's1', section: 'sessions', label: 'Fix CI checks', detail: 'mahcode', onSelect: () => {} },
  { id: 'a1', section: 'actions', label: 'New workspace', keywords: 'create worktree', onSelect: () => {} },
];

describe('CommandPalette (§5.4)', () => {
  it('scores exact substrings above fuzzy subsequences', () => {
    const exact = fuzzyScore('promo', 'EU Promo Checkout');
    const fuzzy = fuzzyScore('epc', 'EU Promo Checkout');
    expect(exact).not.toBeNull();
    expect(fuzzy).not.toBeNull();
    expect(exact!).toBeGreaterThan(fuzzy!);
    expect(fuzzyScore('zzz', 'EU Promo Checkout')).toBeNull();
  });

  it('restricts results to actions when prefixed with >', () => {
    const matches = filterPaletteItems(items, '>new');
    expect(matches.map((m) => m.id)).toEqual(['a1']);
  });

  it('renders dialog with sections when open and nothing when closed', () => {
    expect(renderToStaticMarkup(<CommandPalette open={false} items={items} onClose={() => {}} />)).toBe('');
    const html = renderToStaticMarkup(<CommandPalette open items={items} onClose={() => {}} />);
    expect(html).toContain('role="dialog"');
    expect(html).toContain('EU Promo Checkout');
    expect(html).toContain('New workspace');
  });
});
