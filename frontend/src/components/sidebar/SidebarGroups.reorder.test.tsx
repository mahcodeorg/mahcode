// @vitest-environment happy-dom
import { act } from 'react';
import { createRoot } from 'react-dom/client';
import { describe, expect, it, vi } from 'vitest';
import type { ProjectRecord } from '../../api/types';
import type { WorkspaceRecord } from '../../api/workspaces';
import type { SidebarGroup, WorkspaceNode } from '../../sidebar/workspaceTreeModel';
import { WORKSPACE_DRAG_TYPE } from '../../sidebar/workspaceOrder';
import { SidebarGroups } from './SidebarGroups';

const project: ProjectRecord = { id: 'p1', name: 'p', path: '/p', created_at: '2026-12-01T00:00:00Z' };

function node(id: string, children: WorkspaceNode[] = []): WorkspaceNode {
  const workspace: WorkspaceRecord = {
    id, project_id: 'p1', path: `/${id}`, kind: 'managed', name: id, display_name: null, base_ref: null,
    parent_workspace_id: null, created_by_session_id: null, note: '', setup_state: 'none', pinned_at: null,
    archived_at: null, sort_order: null, last_activity_at: project.created_at, created_at: project.created_at,
    git: null,
  };
  return { workspace, project, sessions: [], state: 'idle', label: id, children };
}

const groups: SidebarGroup[] = [
  { key: 'project:p1', label: 'p', project, workspaces: [node('a', [node('k1'), node('k2')]), node('b')] },
];

function drag(el: Element, type: string, data: object) {
  const event = new Event(type, { bubbles: true, cancelable: true });
  Object.assign(event, { dataTransfer: data, clientY: -1 });
  act(() => {
    el.dispatchEvent(event);
  });
  return event;
}

describe('workspace drag reordering', () => {
  it('moves a workspace among its siblings and a worktree among its own', () => {
    const onMoveWorkspace = vi.fn();
    const host = document.createElement('div');
    document.body.appendChild(host);
    const root = createRoot(host);
    act(() =>
      root.render(
        <SidebarGroups groups={groups} collapsed={new Set()} showModels onMoveWorkspace={onMoveWorkspace} />,
      ),
    );
    const data = { setData: vi.fn(), types: [WORKSPACE_DRAG_TYPE], effectAllowed: '', dropEffect: '' };
    const item = (id: string) => host.querySelector(`[data-reorder-id="${id}"]`)!;
    const handle = (id: string) => item(id).querySelector('[draggable="true"]')!;

    drag(handle('b'), 'dragstart', data);
    expect(data.setData).toHaveBeenCalledWith(WORKSPACE_DRAG_TYPE, 'b');
    drag(item('a'), 'drop', data);
    expect(onMoveWorkspace).toHaveBeenLastCalledWith({ id: 'b', targetId: 'a', place: 'before' });

    drag(handle('k2'), 'dragstart', data);
    expect(drag(item('k1'), 'dragover', data).defaultPrevented).toBe(true);
    expect(host.querySelector('[data-testid="reorder-drop-line"]')).not.toBeNull();
    drag(item('k1'), 'drop', data);
    expect(onMoveWorkspace).toHaveBeenLastCalledWith({ id: 'k2', targetId: 'k1', place: 'before' });

    // A worktree cannot leave its parent's list.
    drag(handle('k2'), 'dragstart', data);
    expect(drag(item('b'), 'dragover', data).defaultPrevented).toBe(false);
    act(() => root.unmount());
    host.remove();
  });
});
