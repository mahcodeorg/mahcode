import type { ProjectRecord, SessionRecord } from '../api/types';
import type { HostInfo, WorkspaceRecord } from '../api/workspaces';

export const SESSION_A = '11111111-1111-1111-1111-111111111111';
export const SESSION_B = '22222222-2222-2222-2222-222222222222';

export function project(id: string, name = id): ProjectRecord {
  return { id, name, path: `/repo/${name}`, created_at: '2026-12-01T00:00:00Z', sort_order: 0 };
}

export function workspace(id: string, projectId: string, name = id): WorkspaceRecord {
  return {
    id,
    project_id: projectId,
    path: `/repo/${name}`,
    kind: 'primary',
    name,
    display_name: name,
    base_ref: null,
    parent_workspace_id: null,
    created_by_session_id: null,
    note: '',
    setup_state: 'none',
    pinned_at: null,
    archived_at: null,
    sort_order: 0,
    last_activity_at: '2026-12-20T20:00:00Z',
    created_at: '2026-12-01T00:00:00Z',
    git: { branch: 'main', ahead: 0, behind: 0, dirty_files: 0, insertions: 0, deletions: 0 },
  };
}

export function session(id: string, projectId: string, workspaceId: string, title: string): SessionRecord {
  return {
    id,
    project_id: projectId,
    workspace_id: workspaceId,
    parent_session_id: null,
    agent: 'coder',
    title,
    status: 'idle',
    selected_model: 'anthropic/claude-sonnet-4',
    created_at: '2026-12-20T19:00:00Z',
    updated_at: '2026-12-20T19:55:00Z',
  };
}

export function hostInfo(id: string, overrides: Partial<HostInfo> = {}): HostInfo {
  return { id, hostname: `${id}.local`, platform: 'linux', version: '1.1.0', is_local_request: false, ...overrides };
}
