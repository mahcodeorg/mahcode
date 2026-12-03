import { describe, expect, it, vi } from 'vitest';
import { ApiError } from '../api/errors';
import type { ProjectRecord, SessionRecord } from '../api/types';
import { projectSessionStats, removeProject, removeProjectMessage, type RemoveProjectDeps } from './projectActions';

const project: ProjectRecord = { id: 'p1', name: 'alpha', path: '/code/alpha', created_at: '2026-01-01T00:00:00Z' };

function session(id: string, extra: Partial<SessionRecord> = {}): SessionRecord {
  return {
    id,
    project_id: 'p1',
    parent_session_id: null,
    agent: 'Code',
    title: id,
    status: 'idle',
    created_at: '2026-01-01T00:00:00Z',
    updated_at: '2026-01-01T00:00:00Z',
    ...extra,
  };
}

function deps(overrides: Partial<RemoveProjectDeps> = {}): RemoveProjectDeps {
  return {
    deleteProject: vi.fn().mockResolvedValue({ id: 'p1', deleted_sessions: ['a', 'b'] }),
    removeSession: vi.fn(),
    refresh: vi.fn(),
    onActiveDeleted: vi.fn(),
    activeId: null,
    notify: vi.fn(),
    ...overrides,
  };
}

describe('projectSessionStats', () => {
  it('counts top-level sessions of the project and running sessions at any depth', () => {
    const sessions = [
      session('a'),
      session('b', { parent_session_id: 'a', status: 'running' }),
      session('c', { status: 'running' }),
      session('d', { project_id: 'other' }),
    ];
    expect(projectSessionStats(sessions, 'p1')).toEqual({ sessions: 2, running: 2 });
    expect(projectSessionStats([], 'p1')).toEqual({ sessions: 0, running: 0 });
  });

  it('excludes attached sessions when owner exists and includes them when owner is missing', () => {
    const sessions = [
      session('a'),
      session('b', { owner_session_id: 'a', status: 'running' }),
      session('c', { owner_session_id: 'missing', status: 'idle' }),
    ];
    expect(projectSessionStats(sessions, 'p1')).toEqual({ sessions: 2, running: 1 });
  });
});

describe('removeProjectMessage', () => {
  it('says sessions are deleted and files are kept', () => {
    const text = removeProjectMessage(project, { sessions: 3, running: 0 });
    expect(text).toContain('permanently deletes its 3 sessions');
    expect(text).toContain('/code/alpha are not touched');
  });

  it('handles singular and empty projects', () => {
    expect(removeProjectMessage(project, { sessions: 1, running: 0 })).toContain('its 1 session, including subagent history');
    expect(removeProjectMessage(project, { sessions: 0, running: 0 })).toContain('It has no sessions');
  });
});

describe('removeProject', () => {
  it('drops deleted sessions, clears the active one, and refreshes', async () => {
    const d = deps({ activeId: 'b' });
    await expect(removeProject(project, d)).resolves.toBe(true);
    expect(d.deleteProject).toHaveBeenCalledWith('p1');
    expect(d.removeSession).toHaveBeenCalledTimes(2);
    expect(d.onActiveDeleted).toHaveBeenCalledOnce();
    expect(d.refresh).toHaveBeenCalledOnce();
  });

  it('keeps the active session when it was not in the project', async () => {
    const d = deps({ activeId: 'z' });
    await removeProject(project, d);
    expect(d.onActiveDeleted).not.toHaveBeenCalled();
  });

  it('explains a 409 busy conflict and changes nothing locally', async () => {
    const d = deps({ deleteProject: vi.fn().mockRejectedValue(new ApiError('409 busy', 409)) });
    await expect(removeProject(project, d)).resolves.toBe(false);
    expect(d.notify).toHaveBeenCalledWith(expect.stringContaining('still running'), 'error');
    expect(d.removeSession).not.toHaveBeenCalled();
    expect(d.refresh).not.toHaveBeenCalled();
  });

  it('treats 404 as already removed', async () => {
    const d = deps({ deleteProject: vi.fn().mockRejectedValue(new ApiError('404', 404)) });
    await expect(removeProject(project, d)).resolves.toBe(true);
    expect(d.refresh).toHaveBeenCalledOnce();
  });

  it('reports an old daemon without the route', async () => {
    const d = deps({ deleteProject: vi.fn().mockRejectedValue(new ApiError('405', 405)) });
    await removeProject(project, d);
    expect(d.notify).toHaveBeenCalledWith(expect.stringContaining('update the mahcode daemon'), 'error');
  });
});
