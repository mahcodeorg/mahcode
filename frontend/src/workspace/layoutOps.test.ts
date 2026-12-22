import { describe, expect, it } from 'vitest';
import { createDefaultSessionLayout, createEmptyLayout, findTabByRef, listLeafGroups } from '../layout/model';
import {
  closeFocusedOp,
  closeSessionOp,
  closedTabOf,
  cycleGroupOp,
  cycleTabOp,
  focusedSessionId,
  focusedTabKind,
  hasTabShell,
  openSessionOp,
  openTerminalOp,
  openViewTabOp,
  replacePreviewSessionOp,
  splitFocusedOp,
  splitTabOp,
  tabCount,
} from './layoutOps';

const base = () => createDefaultSessionLayout('s1', 't1', 'g1');
let n = 0;
const ids = () => ({ tabId: `t-new${++n}`, groupId: `g-new${n}` });

describe('layout ops', () => {
  it('focuses an existing tab instead of duplicating it', () => {
    const two = openSessionOp('s2', ids())(base());
    const again = openSessionOp('s1', ids())(two);
    expect(Object.keys(again.tabs)).toHaveLength(2);
    expect(focusedSessionId(again)).toBe('s1');
  });

  it('opens a new session as a tab in the focused group', () => {
    const next = openSessionOp('s2', ids())(base());
    expect(next.groups.g1?.tab_ids).toHaveLength(2);
    expect(focusedSessionId(next)).toBe('s2');
  });

  it('opens in a new split to the right', () => {
    const next = openSessionOp('s2', ids(), { split: true })(base());
    expect(listLeafGroups(next.root)).toHaveLength(2);
    expect(next.root).toMatchObject({ type: 'split', dir: 'row' });
    expect(focusedSessionId(next)).toBe('s2');
    expect(findTabByRef(next, 'session', 's1')?.groupId).toBe('g1');
  });

  it('splits the focused group into an empty focused group, and drops it again', () => {
    const split = splitFocusedOp('column', 'g2')(base());
    expect(split.active_group_id).toBe('g2');
    expect(focusedSessionId(split)).toBeNull();
    const closed = closeFocusedOp()(split);
    expect(listLeafGroups(closed.root)).toEqual(['g1']);
    expect(closeFocusedOp()(closed).groups.g1?.tab_ids).toEqual([]);
  });

  it('splits a tab out only when its group keeps another tab', () => {
    const single = base();
    expect(splitTabOp('t1', 'row', 'g2')(single)).toBe(single);
    const two = openSessionOp('s2', { tabId: 't2', groupId: 'x' })(base());
    const out = splitTabOp('t2', 'row', 'g2')(two);
    expect(out.groups.g2?.tab_ids).toEqual(['t2']);
    expect(out.groups.g1?.tab_ids).toEqual(['t1']);
  });

  it('closes tabs without touching other sessions and by session id', () => {
    const two = openSessionOp('s2', { tabId: 't2', groupId: 'x' })(base());
    expect(focusedSessionId(closeFocusedOp()(two))).toBe('s1');
    const gone = closeSessionOp('s1')(two);
    expect(Object.values(gone.tabs).map((t) => t.ref)).toEqual(['s2']);
    expect(closedTabOf(two, 't2')).toEqual({ kind: 'session', ref: 's2' });
  });

  it('cycles groups and tabs', () => {
    const split = openSessionOp('s2', { tabId: 't2', groupId: 'g2' }, { split: true })(base());
    expect(cycleGroupOp(-1)(split).active_group_id).toBe('g1');
    expect(cycleGroupOp(1)(split).active_group_id).toBe('g1');
    const two = openSessionOp('s2', { tabId: 't2', groupId: 'x' })(base());
    expect(focusedSessionId(cycleTabOp(1)(two))).toBe('s1');
  });
});

describe('replacePreviewSessionOp (single preview slot)', () => {
  it('replaces the unpinned active session tab in place instead of piling up tabs', () => {
    const s1 = base();
    const s2 = replacePreviewSessionOp('s2', ids())(s1);
    expect(s2.groups.g1?.tab_ids).toHaveLength(1);
    expect(focusedSessionId(s2)).toBe('s2');

    const s3 = replacePreviewSessionOp('s3', ids())(s2);
    expect(s3.groups.g1?.tab_ids).toHaveLength(1);
    expect(focusedSessionId(s3)).toBe('s3');
  });

  it('preserves terminal tabs while replacing the preview session tab', () => {
    const withTerm = openTerminalOp('term-1', ids(), { title: 'Terminal' })(base());
    const replaced = replacePreviewSessionOp('s2', ids())(withTerm);
    const group = replaced.groups[replaced.active_group_id]!;
    expect(group.tab_ids).toHaveLength(2);
    expect(findTabByRef(replaced, 'terminal', 'term-1')).not.toBeNull();
    expect(findTabByRef(replaced, 'session', 's1')).toBeNull();
    expect(focusedSessionId(replaced)).toBe('s2');
  });

  it('opens in a split pane when split: true is requested', () => {
    const split = replacePreviewSessionOp('s2', ids(), { split: true })(base());
    expect(listLeafGroups(split.root)).toHaveLength(2);
    expect(focusedSessionId(split)).toBe('s2');
    expect(findTabByRef(split, 'session', 's1')?.groupId).toBe('g1');
  });

  it('does not overwrite a globally pinned session and returns focus to it when preview closes', () => {
    const pinned = new Set(['manager']);
    const start = createDefaultSessionLayout('manager', 't-mgr', 'g1');

    // Click a running managed session: opens in its own preview tab, leaving Manager in MRU.
    const withChild = replacePreviewSessionOp('child-1', ids(), { pinnedSessionIds: pinned })(start);
    expect(withChild.groups.g1?.tab_ids).toHaveLength(2);
    expect(findTabByRef(withChild, 'session', 'manager')).not.toBeNull();
    expect(focusedSessionId(withChild)).toBe('child-1');

    // Clicking a second managed session replaces only the preview tab, never Manager.
    const withChild2 = replacePreviewSessionOp('child-2', ids(), { pinnedSessionIds: pinned })(withChild);
    expect(withChild2.groups.g1?.tab_ids).toHaveLength(2);
    expect(findTabByRef(withChild2, 'session', 'manager')).not.toBeNull();
    expect(findTabByRef(withChild2, 'session', 'child-1')).toBeNull();
    expect(focusedSessionId(withChild2)).toBe('child-2');

    // Closing the preview tab returns focus cleanly to Manager with tab shell intact.
    const afterClose = closeFocusedOp()(withChild2);
    expect(tabCount(afterClose)).toBe(1);
    expect(afterClose.groups.g1?.active_tab_id).toBe('t-mgr');
    expect(focusedSessionId(afterClose)).toBe('manager');
    expect(hasTabShell(afterClose, pinned.size)).toBe(true);
  });

  it('keeps hasTabShell true on empty layout only when pinned tabs remain', () => {
    const empty = createEmptyLayout('g1');
    expect(hasTabShell(null, 0)).toBe(false);
    expect(hasTabShell(null, 1)).toBe(false);
    expect(hasTabShell(empty, 0)).toBe(false);
    expect(hasTabShell(empty, 1)).toBe(true);
  });
});

describe('openViewTabOp', () => {
  it('opens Memories and Automations as reusable tabs and reports focusedTabKind', () => {
    const withMem = openViewTabOp('memories', ids())(base());
    expect(focusedTabKind(withMem)).toBe('memories');
    expect(focusedSessionId(withMem)).toBeNull();
    const memTab = findTabByRef(withMem, 'memories', 'memories');
    expect(memTab && withMem.tabs[memTab.tabId]?.title).toBe('Memories');

    const withAuto = openViewTabOp('automations', ids())(withMem);
    expect(focusedTabKind(withAuto)).toBe('automations');
    expect(Object.keys(withAuto.tabs)).toHaveLength(3);

    const backToMem = openViewTabOp('memories', ids())(withAuto);
    expect(focusedTabKind(backToMem)).toBe('memories');
    expect(Object.keys(backToMem.tabs)).toHaveLength(3);
  });
});

describe('openTerminalOp', () => {
  it('adds a focused terminal tab next to the sessions and reuses it when reopened', () => {
    const next = openTerminalOp('term-1', ids(), { title: 'Terminal' })(base());
    const found = findTabByRef(next, 'terminal', 'term-1');
    expect(found && next.tabs[found.tabId]?.title).toBe('Terminal');
    const group = next.groups[next.active_group_id]!;
    expect(group.active_tab_id).toBe(found?.tabId);
    expect(group.tab_ids).toHaveLength(2);
    const again = openTerminalOp('term-1', ids())(next);
    expect(Object.keys(again.tabs)).toHaveLength(2);
  });
});
