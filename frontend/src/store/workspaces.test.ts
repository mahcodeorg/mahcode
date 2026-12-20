import { describe, expect, it } from 'vitest';
import type { WorkspaceRecord } from '../api/workspaces';
import {
  initialWorkspaceState,
  selectWorkspaceById,
  selectWorkspacesForProject,
  workspaceReducer,
} from './workspaces';

function makeWorkspace(overrides: Partial<WorkspaceRecord> & { id: string }): WorkspaceRecord {
  return {
    project_id: 'proj-1',
    path: `/repo/${overrides.id}`,
    kind: 'managed',
    name: overrides.id,
    display_name: null,
    base_ref: 'main',
    parent_workspace_id: null,
    created_by_session_id: null,
    note: '',
    setup_state: 'none',
    pinned_at: null,
    archived_at: null,
    sort_order: null,
    last_activity_at: '2026-12-20T20:00:00Z',
    created_at: '2026-12-20T19:00:00Z',
    git: null,
    ...overrides,
  };
}

describe('workspaceReducer & selectors', () => {
  it('sets workspaces immutably', () => {
    const ws1 = makeWorkspace({ id: 'w1', project_id: 'p1' });
    const ws2 = makeWorkspace({ id: 'w2', project_id: 'p2' });
    const next = workspaceReducer(initialWorkspaceState, {
      type: 'set',
      workspaces: [ws1, ws2],
    });
    expect(initialWorkspaceState.byId).toEqual({});
    expect(Object.keys(next.byId)).toEqual(['w1', 'w2']);
    expect(selectWorkspaceById(next, 'w1')).toBe(ws1);
    expect(selectWorkspaceById(next, 'missing')).toBeNull();
    expect(selectWorkspaceById(next, null)).toBeNull();
  });

  it('upserts new and updated workspaces', () => {
    const ws1 = makeWorkspace({ id: 'w1', note: 'first' });
    const s1 = workspaceReducer(initialWorkspaceState, { type: 'upsert', workspace: ws1 });
    const updated = makeWorkspace({ id: 'w1', note: 'updated' });
    const s2 = workspaceReducer(s1, { type: 'upsert', workspace: updated });
    expect(s1.byId.w1?.note).toBe('first');
    expect(s2.byId.w1?.note).toBe('updated');
  });

  it('removes a workspace and clears activeId when the active workspace is removed', () => {
    const ws1 = makeWorkspace({ id: 'w1' });
    const ws2 = makeWorkspace({ id: 'w2' });
    const seeded = workspaceReducer(
      workspaceReducer(initialWorkspaceState, { type: 'set', workspaces: [ws1, ws2] }),
      { type: 'setActive', workspaceId: 'w1' },
    );
    const same = workspaceReducer(seeded, { type: 'remove', workspaceId: 'missing' });
    expect(same).toBe(seeded);

    const removed = workspaceReducer(seeded, { type: 'remove', workspaceId: 'w1' });
    expect(removed.byId.w1).toBeUndefined();
    expect(removed.byId.w2).toBe(ws2);
    expect(removed.activeId).toBeNull();
  });

  it('preserves activeId when removing a different workspace', () => {
    const ws1 = makeWorkspace({ id: 'w1' });
    const ws2 = makeWorkspace({ id: 'w2' });
    const seeded = workspaceReducer(
      workspaceReducer(initialWorkspaceState, { type: 'set', workspaces: [ws1, ws2] }),
      { type: 'setActive', workspaceId: 'w1' },
    );
    const removed = workspaceReducer(seeded, { type: 'remove', workspaceId: 'w2' });
    expect(removed.activeId).toBe('w1');
  });

  it('updates loading, error, and activeId flags', () => {
    let state = workspaceReducer(initialWorkspaceState, { type: 'setLoading', loading: true });
    expect(state.loading).toBe(true);
    state = workspaceReducer(state, { type: 'setError', error: 'boom' });
    expect(state.error).toBe('boom');
    state = workspaceReducer(state, { type: 'setActive', workspaceId: 'w9' });
    expect(state.activeId).toBe('w9');
    state = workspaceReducer(state, { type: 'setError', error: null });
    expect(state.error).toBeNull();
  });

  it('filters workspaces by project', () => {
    const ws1 = makeWorkspace({ id: 'w1', project_id: 'p1' });
    const ws2 = makeWorkspace({ id: 'w2', project_id: 'p2' });
    const ws3 = makeWorkspace({ id: 'w3', project_id: 'p1' });
    const state = workspaceReducer(initialWorkspaceState, {
      type: 'set',
      workspaces: [ws1, ws2, ws3],
    });
    expect(selectWorkspacesForProject(state, 'p1')).toEqual([ws1, ws3]);
    expect(selectWorkspacesForProject(state, 'p3')).toEqual([]);
  });
});
