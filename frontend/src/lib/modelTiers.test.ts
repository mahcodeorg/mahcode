import { describe, expect, it } from 'vitest';
import type { ModelInfo } from '../api/types';
import { buildNavItems, groupModels, navKey, placeFlyout, splitModelTiers, type NavState } from './modelTiers';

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

const closed: NavState = { activeIndex: -1, open: null, flyoutIndex: -1 };

describe('splitModelTiers', () => {
  it('splits primary and secondary, treating absent flag as primary', () => {
    const { primary, secondary } = splitModelTiers(MODELS);
    expect(primary.map((x) => x.id)).toEqual(['claude-code/opus', 'claude-code/sonnet', 'wirellm/smart']);
    expect(secondary.map((x) => x.id)).toEqual(['claude-code/claude-opus-4-1', 'claude-code/claude-sonnet-4-0']);
  });
});

describe('buildNavItems', () => {
  it('hides secondary models behind a More row when not searching', () => {
    const items = buildNavItems(groupModels(MODELS, ''), '');
    expect(items.map((i) => (i.kind === 'more' ? `more:${i.models.length}` : i.model.id))).toEqual([
      'claude-code/opus',
      'claude-code/sonnet',
      'more:2',
      'wirellm/smart',
    ]);
  });

  it('adds no More row for a group without secondary models', () => {
    const items = buildNavItems(groupModels([m('wirellm/smart')], ''), '');
    expect(items.some((i) => i.kind === 'more')).toBe(false);
  });

  it('includes secondary models in search results without a More row', () => {
    const items = buildNavItems(groupModels(MODELS, 'opus 4'), 'opus 4');
    expect(items.some((i) => i.kind === 'more')).toBe(false);
    expect(items.some((i) => i.kind === 'model' && i.model.id === 'claude-code/claude-opus-4-1')).toBe(true);
  });

  it('expands secondary models inline under the More row in accordion mode', () => {
    const items = buildNavItems(groupModels(MODELS, ''), '', 'claude-code');
    expect(items[3]).toMatchObject({ kind: 'model', nested: true, model: { id: 'claude-code/claude-opus-4-1' } });
  });
});

describe('navKey', () => {
  const items = buildNavItems(groupModels(MODELS, ''), '');
  const onMore: NavState = { ...closed, activeIndex: 2 };

  it('opens the flyout with ArrowRight or Enter on the More row', () => {
    expect(navKey(onMore, 'ArrowRight', items, false).state).toEqual({ activeIndex: 2, open: 'claude-code', flyoutIndex: 0 });
    expect(navKey(onMore, 'Enter', items, false).state.open).toBe('claude-code');
  });

  it('moves within the flyout and selects with Enter', () => {
    const opened: NavState = { activeIndex: 2, open: 'claude-code', flyoutIndex: 0 };
    const down = navKey(opened, 'ArrowDown', items, false);
    expect(down.state.flyoutIndex).toBe(1);
    expect(navKey(down.state, 'ArrowDown', items, false).state.flyoutIndex).toBe(0);
    expect(navKey(down.state, 'Enter', items, false).choose).toBe('claude-code/claude-sonnet-4-0');
  });

  it('closes only the flyout on ArrowLeft / Escape and returns to the More row', () => {
    const opened: NavState = { activeIndex: 0, open: 'claude-code', flyoutIndex: 1 };
    for (const key of ['ArrowLeft', 'Escape']) {
      const r = navKey(opened, key, items, false);
      expect(r.handled).toBe(true);
      expect(r.state).toEqual({ activeIndex: 2, open: null, flyoutIndex: -1 });
    }
  });

  it('leaves Escape unhandled when no flyout is open (picker closes)', () => {
    expect(navKey(onMore, 'Escape', items, false).handled).toBe(false);
  });

  it('chooses a primary model with Enter and ignores typing', () => {
    expect(navKey({ ...closed, activeIndex: 0 }, 'Enter', items, false).choose).toBe('claude-code/opus');
    expect(navKey(onMore, 'a', items, false).handled).toBe(false);
  });

  it('inline mode: ArrowLeft from a nested row collapses back to the More row', () => {
    const inlineItems = buildNavItems(groupModels(MODELS, ''), '', 'claude-code');
    const r = navKey({ activeIndex: 4, open: 'claude-code', flyoutIndex: -1 }, 'ArrowLeft', inlineItems, true);
    expect(r.state).toEqual({ activeIndex: 2, open: null, flyoutIndex: -1 });
  });
});

describe('placeFlyout', () => {
  const size = { width: 320, height: 200 };
  it('prefers the right side, top-aligned with the row', () => {
    expect(placeFlyout({ left: 100, right: 420 }, { top: 300 }, { width: 1400, height: 900 }, size)).toEqual({
      mode: 'right', left: 424, top: 300, maxHeight: 884,
    });
  });
  it('clamps vertically to the viewport', () => {
    const p = placeFlyout({ left: 100, right: 420 }, { top: 850 }, { width: 1400, height: 900 }, size);
    expect(p).toMatchObject({ mode: 'right', top: 692 });
  });
  it('falls back to the left side when the right overflows', () => {
    expect(placeFlyout({ left: 900, right: 1220 }, { top: 10 }, { width: 1300, height: 900 }, size)).toMatchObject({ mode: 'left', left: 576 });
  });
  it('goes inline on narrow viewports or when neither side fits', () => {
    expect(placeFlyout({ left: 0, right: 320 }, { top: 0 }, { width: 400, height: 800 }, size)).toEqual({ mode: 'inline' });
    expect(placeFlyout({ left: 200, right: 520 }, { top: 0 }, { width: 700, height: 800 }, size)).toEqual({ mode: 'inline' });
  });
});
