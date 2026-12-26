// @vitest-environment happy-dom
import { act } from 'react';
import { createRoot } from 'react-dom/client';
import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it, vi } from 'vitest';
import type { ProjectRecord, SessionRecord } from '../../api/types';
import { DEFAULT_UI_PREFS } from '../../api/uiState';
import type { WorkspaceRecord } from '../../api/workspaces';
import { pinnedFirst } from './sessionOrder';
import type { SidebarActions } from './sidebarActions';
import { SessionContextMenu } from './SidebarMenus';
import { WorkspaceCard } from './WorkspaceCard';
import { WorkspaceSidebar } from './WorkspaceSidebar';

const workspace: WorkspaceRecord = {
  id: 'w1',
  project_id: 'p1',
  path: '/repo',
  kind: 'managed',
  name: 'feat',
  display_name: null,
  base_ref: null,
  parent_workspace_id: null,
  created_by_session_id: null,
  note: '',
  setup_state: 'none',
  pinned_at: '2026-12-20T00:00:00Z',
  archived_at: null,
  sort_order: null,
  last_activity_at: '2026-12-20T20:00:00Z',
  created_at: '2026-12-01T00:00:00Z',
  git: null,
};

const project: ProjectRecord = { id: 'p1', name: 'mahcode', path: '/repo', created_at: '2026-12-01T00:00:00Z', sort_order: 0 };

function session(id: string, title: string, extra: Partial<SessionRecord> = {}): SessionRecord {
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
    ...extra,
  };
}

const noop = vi.fn();
const actions = {
  session: {},
  workspace: {},
  project: { stats: () => ({ sessions: 0, running: 0 }) },
} as unknown as SidebarActions;

describe('sidebar entry points', () => {
  it('orders pinned sessions first and keeps recency otherwise', () => {
    const list = [session('a', 'A'), session('b', 'B', { pinned_at: 'x' }), session('c', 'C')];
    expect(pinnedFirst(list).map((s) => s.id)).toEqual(['b', 'a', 'c']);
  });

  it('shows pinned sessions at the top of the card with a pin mark and a row menu button', () => {
    const html = renderToStaticMarkup(
      <WorkspaceCard
        workspace={workspace}
        sessions={[session('a', 'Alpha'), session('b', 'Bravo', { pinned_at: 'x' })]}
        state="idle"
        onOpenSessionMenu={noop}
        onOpenWorkspaceMenu={noop}
      />,
    );
    expect(html.indexOf('Bravo')).toBeLessThan(html.indexOf('Alpha'));
    expect(html).toContain('aria-label="Pinned"');
    expect(html).toContain('Actions for Alpha');
    expect(html).toContain('Actions for feat');
  });

  it('omits menu buttons when no handlers are given', () => {
    const html = renderToStaticMarkup(<WorkspaceCard workspace={workspace} sessions={[session('a', 'Alpha')]} state="idle" />);
    expect(html).not.toContain('Actions for');
  });

  it('adds a project actions button and a search hook only with actions', () => {
    const props = {
      projects: [project],
      workspaces: [workspace],
      sessions: [session('a', 'Alpha', { archived_at: 'x' }), session('b', 'Bravo')],
      prefs: { ...DEFAULT_UI_PREFS.sidebar },
    };
    const withActions = renderToStaticMarkup(<WorkspaceSidebar {...props} actions={actions} />);
    expect(withActions).toContain('mahcode actions');
    expect(withActions).toContain('data-sidebar-search');
    expect(withActions).toContain('Bravo');
    expect(withActions).not.toContain('Alpha');
    expect(renderToStaticMarkup(<WorkspaceSidebar {...props} />)).not.toContain('mahcode actions');
  });

  it('renders Copy session name and Fork session and calls actions directly without opening a dialog', async () => {
    const target = session('s1', 'Design review');
    const fork = vi.fn();
    const copyName = vi.fn();
    const open = vi.fn();
    const onClose = vi.fn();
    const menuActions = {
      session: {
        rename: vi.fn(),
        fork,
        togglePin: vi.fn(),
        toggleRead: vi.fn(),
        toggleArchive: vi.fn(),
        remove: vi.fn(),
        copyName,
        copyId: vi.fn(),
        copyResume: vi.fn(),
        move: vi.fn(),
      },
      workspace: {},
      project: { stats: () => ({ sessions: 0, running: 0 }) },
    } as unknown as SidebarActions;

    const host = document.createElement('div');
    document.body.appendChild(host);
    const root = createRoot(host);
    await act(async () => {
      root.render(
        <SessionContextMenu
          session={target}
          canMove={false}
          selectedCount={1}
          actions={menuActions}
          at={{ x: 10, y: 10 }}
          onClose={onClose}
          open={open}
        />,
      );
    });

    const items = Array.from(document.body.querySelectorAll<HTMLButtonElement>('[role="menuitem"]'));
    const forkBtn = items.find((el) => el.textContent?.includes('Fork session'));
    const copyNameBtn = items.find((el) => el.textContent?.includes('Copy session name'));
    expect(forkBtn).toBeDefined();
    expect(copyNameBtn).toBeDefined();

    await act(async () => forkBtn?.click());
    expect(fork).toHaveBeenCalledWith(target);
    expect(open).not.toHaveBeenCalled();

    await act(async () => copyNameBtn?.click());
    expect(copyName).toHaveBeenCalledWith(target);
    expect(open).not.toHaveBeenCalled();

    await act(async () => root.unmount());
    host.remove();
  });
});
