// @vitest-environment happy-dom
import { act } from 'react';
import { createRoot } from 'react-dom/client';
import { describe, expect, it, vi } from 'vitest';
import type { ApiClient } from '../api/http';
import type { SessionRecord } from '../api/types';
import type { SidebarActions } from '../components/sidebar/sidebarActions';
import { useSidebarActions } from './useSidebarActions';

const copyText = vi.hoisted(() => vi.fn(async () => true));
const toast = vi.hoisted(() => vi.fn());

vi.mock('../lib/clipboard', () => ({ copyText }));
vi.mock('../components/ui/Toast', () => ({ toast }));

function makeSession(id: string, title: string | null): SessionRecord {
  return {
    id,
    project_id: 'p1',
    workspace_id: 'w1',
    parent_session_id: null,
    agent: 'coder',
    title,
    status: 'idle',
    selected_model: null,
    created_at: '2026-12-20T19:00:00Z',
    updated_at: '2026-12-20T19:55:00Z',
  };
}

async function mount(api: ApiClient) {
  const upsertSession = vi.fn();
  const select = vi.fn();
  const refresh = vi.fn();
  let actions!: SidebarActions;
  function Probe() {
    actions = useSidebarActions({
      api,
      baseUrl: 'http://localhost:8080',
      data: {
        projects: [],
        sessions: [],
        patchSession: vi.fn(),
        patchProjects: vi.fn(),
        removeSession: vi.fn(),
        upsertSession,
        refresh,
      },
      tree: {
        workspaces: [],
        upsert: vi.fn(),
        refresh: vi.fn(),
      },
      activeId: null,
      select,
      openWorkspace: vi.fn(),
      newSessionIn: vi.fn(),
      moveSession: vi.fn(),
    });
    return null;
  }
  const root = createRoot(document.createElement('div'));
  await act(async () => root.render(<Probe />));
  return { actions, upsertSession, select, refresh, unmount: () => act(async () => root.unmount()) };
}

const settle = () => act(async () => new Promise((resolve) => setTimeout(resolve, 0)));

describe('useSidebarActions', () => {
  it('copies the session name (or Untitled session fallback)', async () => {
    copyText.mockClear();
    const api = { workspaceClient: () => ({ request: vi.fn() }) } as unknown as ApiClient;
    const h = await mount(api);

    h.actions.session.copyName(makeSession('s1', 'API refactor'));
    await settle();
    expect(copyText).toHaveBeenCalledWith('API refactor');

    h.actions.session.copyName(makeSession('s2', '   '));
    await settle();
    expect(copyText).toHaveBeenCalledWith('Untitled session');

    await h.unmount();
  });

  it('forks a session, upserts it, selects it, and refreshes data', async () => {
    toast.mockClear();
    const forked = makeSession('s1-fork', 'API refactor (fork)');
    const forkSession = vi.fn(async () => forked);
    const api = { forkSession, workspaceClient: () => ({ request: vi.fn() }) } as unknown as ApiClient;
    const h = await mount(api);

    h.actions.session.fork(makeSession('s1', 'API refactor'));
    await settle();

    expect(forkSession).toHaveBeenCalledWith('s1');
    expect(h.upsertSession).toHaveBeenCalledWith(forked);
    expect(h.select).toHaveBeenCalledWith('s1-fork');
    expect(h.refresh).toHaveBeenCalled();
    expect(toast).toHaveBeenCalledWith('Session forked', 'info');

    await h.unmount();
  });

  it('shows an error toast when forking fails', async () => {
    toast.mockClear();
    const forkSession = vi.fn(async () => {
      throw new Error('boom');
    });
    const api = { forkSession, workspaceClient: () => ({ request: vi.fn() }) } as unknown as ApiClient;
    const h = await mount(api);

    h.actions.session.fork(makeSession('s1', 'API refactor'));
    await settle();

    expect(toast).toHaveBeenCalledWith('Could not fork session: boom', 'error');
    expect(h.select).not.toHaveBeenCalled();

    await h.unmount();
  });
});
