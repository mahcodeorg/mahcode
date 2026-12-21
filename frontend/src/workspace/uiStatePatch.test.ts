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
});
