import { describe, expect, it } from 'vitest';
import type { SystemEvent } from '../api/types';
import type { WorkspaceRecord } from '../api/workspaces';
import { initialWorkspaceState } from '../store/workspaces';
import { applyWorkspaceEvent, mergeWorkspaceLists, sessionPatchForEvent, treeReducer } from './workspaceEvents';

function ws(id: string, projectId = 'p1', name = id): WorkspaceRecord {
  return {
    id,
    project_id: projectId,
    path: `/r/${id}`,
    kind: 'managed',
    name,
    display_name: null,
    base_ref: null,
    parent_workspace_id: null,
    created_by_session_id: null,
    note: '',
    setup_state: 'none',
    pinned_at: null,
    archived_at: null,
    sort_order: null,
    last_activity_at: '2026-12-20T00:00:00Z',
    created_at: '2026-12-20T00:00:00Z',
    git: null,
  };
}

describe('applyWorkspaceEvent', () => {
  it('creates, updates and deletes workspaces', () => {
    let state = applyWorkspaceEvent(initialWorkspaceState, { type: 'workspace_created', workspace: ws('w1') });
    expect(Object.keys(state.byId)).toEqual(['w1']);
    state = applyWorkspaceEvent(state, { type: 'workspace_updated', workspace: { ...ws('w1'), note: 'hi' } });
    expect(state.byId['w1']?.note).toBe('hi');
    state = applyWorkspaceEvent(state, { type: 'workspace_deleted', workspace_id: 'w1', project_id: 'p1' });
    expect(state.byId).toEqual({});
  });

  it('ignores unrelated events and supports the tree reducer', () => {
    const event: SystemEvent = { type: 'session_idle', session_id: 's1' };
    expect(applyWorkspaceEvent(initialWorkspaceState, event)).toBe(initialWorkspaceState);
    const next = treeReducer(initialWorkspaceState, { type: 'apply', event: { type: 'workspace_created', workspace: ws('w2') } });
    expect(next.byId['w2']).toBeDefined();
    expect(treeReducer(next, { type: 'setLoading', loading: true }).loading).toBe(true);
  });
});

describe('sessionPatchForEvent', () => {
  it('maps attention, read and move events', () => {
    expect(sessionPatchForEvent({ type: 'session_attention_changed', session_id: 's1', attention: 'permission' })).toEqual({
      id: 's1',
      fields: { attention: 'permission' },
    });
    expect(sessionPatchForEvent({ type: 'session_read_changed', session_id: 's1', last_read_at: 't', unread: false })).toEqual({
      id: 's1',
      fields: { last_read_at: 't', unread: false, marked_unread: false },
    });
    expect(
      sessionPatchForEvent({ type: 'session_metadata_changed', session_id: 's1', pinned_at: null, archived_at: null, workspace_id: 'w9' }),
    ).toEqual({ id: 's1', fields: { workspace_id: 'w9' } });
  });

  it('returns null when nothing workspace-related changed', () => {
    expect(sessionPatchForEvent({ type: 'session_metadata_changed', session_id: 's1', pinned_at: null, archived_at: null })).toBeNull();
    expect(sessionPatchForEvent({ type: 'session_idle', session_id: 's1' })).toBeNull();
  });
});

describe('mergeWorkspaceLists', () => {
  it('keeps rows of failed projects and drops removed ones', () => {
    const previous = [ws('a', 'p1'), ws('b', 'p2'), ws('c', 'p3')];
    const merged = mergeWorkspaceLists(
      previous,
      new Map<string, WorkspaceRecord[] | null>([
        ['p1', [ws('a2', 'p1')]],
        ['p2', null],
      ]),
    );
    expect(merged.map((w) => w.id)).toEqual(['a2', 'b']);
  });
});
