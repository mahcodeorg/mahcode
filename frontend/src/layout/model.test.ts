import { describe, expect, it } from 'vitest';
import {
  activateTab,
  closeTab,
  createDefaultSessionLayout,
  listLeafGroups,
  moveTab,
  openTab,
  setSplitRatio,
  splitGroup,
  topCornerGroups,
} from './model';

describe('layout/model (§5.3)', () => {
  it('opens, deduplicates, activates, and closes tabs using MRU order', () => {
    let layout = createDefaultSessionLayout('s1', 't1', 'g1');
    layout = openTab(layout, { id: 't2', kind: 'session', ref: 's2' });
    layout = openTab(layout, { id: 't3', kind: 'diff', ref: 'src/a.ts' });

    // Re-opening same (kind, ref) activates existing tab instead of duplicating.
    layout = openTab(layout, { id: 't-dup', kind: 'session', ref: 's1' });
    expect(Object.keys(layout.tabs)).toHaveLength(3);
    expect(layout.groups.g1!.active_tab_id).toBe('t1');

    // Closing t1 falls back to MRU (t3).
    layout = closeTab(layout, 't1');
    expect(layout.groups.g1!.active_tab_id).toBe('t3');
    expect(layout.groups.g1!.tab_ids).toEqual(['t2', 't3']);

    layout = activateTab(layout, 'g1', 't2');
    expect(layout.groups.g1!.mru).toEqual(['t2', 't3']);
  });

  it('splits groups, moves tabs across groups, clamps ratios, and collapses empty groups', () => {
    let layout = createDefaultSessionLayout('s1', 't1', 'g1');
    layout = openTab(layout, { id: 't2', kind: 'session', ref: 's2' }, 'g1');
    layout = splitGroup(layout, 'g1', 'g2', 'row', { ratio: 0.6 });
    expect(listLeafGroups(layout.root)).toEqual(['g1', 'g2']);
    expect(layout.active_group_id).toBe('g2');

    layout = setSplitRatio(layout, [], 0.99);
    expect(layout.root.type === 'split' && layout.root.ratio).toBe(0.9);

    layout = moveTab(layout, 't2', 'g2');
    expect(layout.groups.g1!.tab_ids).toEqual(['t1']);
    expect(layout.groups.g2!.tab_ids).toEqual(['t2']);

    // Closing last tab in g2 collapses g2 back to single leaf g1.
    layout = closeTab(layout, 't2');
    expect(Object.keys(layout.groups)).toEqual(['g1']);
    expect(layout.root).toEqual({ type: 'leaf', group_id: 'g1' });
    expect(layout.active_group_id).toBe('g1');
  });

  it('reorders tabs within the same group', () => {
    let layout = createDefaultSessionLayout('s1', 't1', 'g1');
    layout = openTab(layout, { id: 't2', kind: 'session', ref: 's2' });
    layout = openTab(layout, { id: 't3', kind: 'session', ref: 's3' });
    layout = moveTab(layout, 't3', 'g1', 0);
    expect(layout.groups.g1!.tab_ids).toEqual(['t3', 't1', 't2']);
  });
});

describe('topCornerGroups', () => {
  it('returns the single group for a leaf', () => {
    expect(topCornerGroups({ type: 'leaf', group_id: 'g1' })).toEqual({ left: 'g1', right: 'g1' });
  });

  it('picks the top-left and top-right panes of nested splits', () => {
    const root = {
      type: 'split' as const,
      dir: 'row' as const,
      ratio: 0.5,
      a: { type: 'leaf' as const, group_id: 'left' },
      b: {
        type: 'split' as const,
        dir: 'column' as const,
        ratio: 0.5,
        a: { type: 'leaf' as const, group_id: 'top-right' },
        b: { type: 'leaf' as const, group_id: 'bottom-right' },
      },
    };
    expect(topCornerGroups(root)).toEqual({ left: 'left', right: 'top-right' });
  });
});
