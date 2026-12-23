import { describe, expect, it } from 'vitest';
import { defaultUiStateDocument } from '../store/sidebarPrefs';
import { applyUiStatePatch, mergeUiStatePatches } from './uiStatePatch';

describe('ui state patches', () => {
  it('applies a one-level-deep merge and replaces arrays', () => {
    const doc = defaultUiStateDocument();
    const next = applyUiStatePatch(doc, {
      prefs: { sidebar: { collapsed: ['project:p1'] }, panels: { right_panel_open: true } },
      active_workspace_id: 'w1',
    });
    expect(next.prefs.sidebar.collapsed).toEqual(['project:p1']);
    expect(next.prefs.sidebar.sort).toBe(doc.prefs.sidebar.sort);
    expect(next.prefs.panels.right_panel_open).toBe(true);
    expect(next.active_workspace_id).toBe('w1');
    expect(applyUiStatePatch(next, {}).active_workspace_id).toBe('w1');
    expect(applyUiStatePatch(next, { active_workspace_id: null }).active_workspace_id).toBeNull();
  });

  it('coalesces pending patches with later keys winning', () => {
    const merged = mergeUiStatePatches(
      { prefs: { sidebar: { sort: 'name' } }, active_workspace_id: 'w1' },
      { prefs: { sidebar: { sort: 'recent', filter: 'unread' }, panels: { sidebar_open: false } } },
    );
    expect(merged).toEqual({
      prefs: { sidebar: { sort: 'recent', filter: 'unread' }, panels: { sidebar_open: false } },
      active_workspace_id: 'w1',
    });
    expect(mergeUiStatePatches(null, { active_workspace_id: 'x' })).toEqual({ active_workspace_id: 'x' });
  });

  it('applies and coalesces pinned_tabs patches without clobbering unrelated fields', () => {
    const doc = defaultUiStateDocument();
    const first = [{ id: 'pin:session:s1', kind: 'session' as const, ref: 's1', title: 'One' }];
    const second = [
      { id: 'pin:memories:memories', kind: 'memories' as const, ref: 'memories', title: 'Memories' },
      ...first,
    ];
    const next = applyUiStatePatch(doc, { pinned_tabs: first });
    expect(next.pinned_tabs).toEqual(first);
    expect(applyUiStatePatch(next, { active_workspace_id: 'w2' }).pinned_tabs).toEqual(first);

    const merged = mergeUiStatePatches(
      { pinned_tabs: first, active_workspace_id: 'w1' },
      { pinned_tabs: second },
    );
    expect(merged).toEqual({ pinned_tabs: second, active_workspace_id: 'w1' });
  });

  it('applies and coalesces usage prefs patches one level deep', () => {
    const doc = defaultUiStateDocument();
    const next = applyUiStatePatch(doc, {
      prefs: { usage: { mode: 'left', hidden: ['opencode-go'] } },
    });
    expect(next.prefs.usage).toEqual({
      mode: 'left',
      hidden: ['opencode-go'],
      order: ['claude', 'codex', 'antigravity', 'opencode-go'],
    });
    expect(next.prefs.sidebar).toEqual(doc.prefs.sidebar);

    const merged = mergeUiStatePatches(
      { prefs: { usage: { mode: 'left', hidden: ['claude'] } } },
      { prefs: { usage: { hidden: ['codex'], order: ['codex', 'claude', 'antigravity', 'opencode-go'] } } },
    );
    expect(merged).toEqual({
      prefs: {
        usage: {
          mode: 'left',
          hidden: ['codex'],
          order: ['codex', 'claude', 'antigravity', 'opencode-go'],
        },
      },
    });
  });
});
