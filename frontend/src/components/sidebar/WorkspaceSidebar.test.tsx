import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';
import type { ProjectRecord, SessionRecord } from '../../api/types';
import { DEFAULT_UI_PREFS, type SidebarPrefs } from '../../api/uiState';
import type { HostInfo, WorkspaceRecord } from '../../api/workspaces';
import { WorkspaceSidebar, type SidebarHostEntry } from './WorkspaceSidebar';

const project: ProjectRecord = {
  id: 'p1',
  name: 'mahcode',
  path: '/repo/mahcode',
  created_at: '2026-12-01T00:00:00Z',
  sort_order: 0,
};

const workspace: WorkspaceRecord = {
  id: 'w1',
  project_id: 'p1',
  path: '/repo/mahcode',
  kind: 'primary',
  name: 'main',
  display_name: 'Sidebar Work',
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
  git: {
    branch: 'feat/sidebar',
    ahead: 1,
    behind: 0,
    dirty_files: 0,
    insertions: 12,
    deletions: 3,
  },
};

const session: SessionRecord = {
  id: 's1',
  project_id: 'p1',
  workspace_id: 'w1',
  parent_session_id: null,
  agent: 'coder',
  title: 'Build sidebar',
  status: 'running',
  selected_model: 'anthropic/claude-sonnet-4',
  created_at: '2026-12-20T19:00:00Z',
  updated_at: '2026-12-20T19:55:00Z',
};

function makeHost(id: string, overrides: Partial<HostInfo> = {}): HostInfo {
  return {
    id,
    hostname: `${id}.local`,
    platform: 'linux',
    version: '1.1.0',
    is_local_request: false,
    ...overrides,
  };
}

function makePrefs(overrides: Partial<SidebarPrefs> = {}): SidebarPrefs {
  return { ...DEFAULT_UI_PREFS.sidebar, ...overrides };
}

describe('WorkspaceSidebar (§5.2)', () => {
  it('renders search icon, Projects header, and WorkspaceCard', () => {
    const html = renderToStaticMarkup(
      <WorkspaceSidebar
        projects={[project]}
        workspaces={[workspace]}
        sessions={[session]}
        prefs={makePrefs()}
        activeWorkspaceId="w1"
        activeSessionId="s1"
      />,
    );
    expect(html).toContain('aria-label="Search workspaces and commands"');
    expect(html).toContain('Search (⌘K)');
    expect(html).toContain('Projects');
    expect(html).toContain('mahcode');
    expect(html).toContain('Sidebar Work');
    expect(html).toContain('Build sidebar');
    expect(html).toContain('New workspace in mahcode');
  });

  it('hides host header with 1 host and shows formatted host headers with >= 2 hosts', () => {
    const oneHost: SidebarHostEntry[] = [
      { info: makeHost('h1', { is_local_request: true, platform: 'linux' }) },
    ];
    const singleHtml = renderToStaticMarkup(
      <WorkspaceSidebar
        hosts={oneHost}
        projects={[project]}
        workspaces={[workspace]}
        sessions={[session]}
        prefs={makePrefs()}
      />,
    );
    expect(singleHtml).not.toContain('Connected hosts');
    expect(singleHtml).not.toContain('Local Linux');

    const twoHosts: SidebarHostEntry[] = [
      { info: makeHost('h1', { is_local_request: true, platform: 'linux' }) },
      { info: makeHost('h2', { hostname: 'box.tailnet' }), name: 'Studio Box' },
    ];
    const multiHtml = renderToStaticMarkup(
      <WorkspaceSidebar
        hosts={twoHosts}
        projects={[project]}
        workspaces={[workspace]}
        sessions={[session]}
        prefs={makePrefs()}
      />,
    );
    expect(multiHtml).toContain('Connected hosts');
    expect(multiHtml).toContain('Local Linux');
    expect(multiHtml).toContain('Studio Box');
    expect(multiHtml).toContain('box.tailnet');

    const filteredHtml = renderToStaticMarkup(
      <WorkspaceSidebar
        hosts={twoHosts}
        projects={[project]}
        workspaces={[workspace]}
        sessions={[session]}
        prefs={makePrefs({ host_filter: ['h2'] })}
      />,
    );
    expect(filteredHtml).not.toContain('Local Linux');
    expect(filteredHtml).toContain('Studio Box');
  });

  it('respects prefs.collapsed for group sections', () => {
    const html = renderToStaticMarkup(
      <WorkspaceSidebar
        projects={[project]}
        workspaces={[workspace]}
        sessions={[session]}
        prefs={makePrefs({ collapsed: ['project:p1'] })}
      />,
    );
    expect(html).toContain('mahcode');
    expect(html).toContain('aria-expanded="false"');
    expect(html).not.toContain('Sidebar Work');
  });

  it('renders neutral empty state when no workspaces match filters', () => {
    const html = renderToStaticMarkup(
      <WorkspaceSidebar
        projects={[project]}
        workspaces={[workspace]}
        sessions={[session]}
        prefs={makePrefs({ filter: 'unread' })}
      />,
    );
    expect(html).toContain('No matching workspaces');
    expect(html).not.toContain('Sidebar Work');
  });
});
