import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';
import { ApiClient } from '../../api/http';
import type { ProjectRecord, SessionRecord } from '../../api/types';
import { DEFAULT_UI_PREFS } from '../../api/uiState';
import type { WorkspaceRecord } from '../../api/workspaces';
import { MahcodeSocket } from '../../api/ws';
import type { AutomationRoute } from '../../lib/automations/route';
import type { ServerConfig } from '../../store/servers';
import { ShellSidebar } from './ShellSidebar';
import { LeftNavRail } from './LeftNavRail';
import { sessionCounts } from './ShellStatusBar';
import { WorkspaceMain, type WorkspaceMainProps } from './WorkspaceMain';
import { WorkspaceView } from './WorkspaceView';

const server: ServerConfig = { id: 'srv', name: 'Local', baseUrl: 'http://127.0.0.1:4040', token: 't' };
const project: ProjectRecord = { id: 'p1', name: 'mahcode', path: '/repo', created_at: '2026-12-01T00:00:00Z' };
const workspace: WorkspaceRecord = {
  id: 'w1',
  project_id: 'p1',
  path: '/repo',
  kind: 'primary',
  name: 'main',
  display_name: 'Shell Wiring',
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
  git: { branch: 'feat/shell', ahead: 1, behind: 0, dirty_files: 2, insertions: 1, deletions: 0 },
};
const session: SessionRecord = {
  id: '11111111-1111-4111-8111-111111111111',
  project_id: 'p1',
  workspace_id: 'w1',
  parent_session_id: null,
  agent: 'coder',
  title: 'Wire the shell',
  status: 'running',
  created_at: '2026-12-20T19:00:00Z',
  updated_at: '2026-12-20T19:55:00Z',
};

const api = new ApiClient(server);
const socket = new MahcodeSocket(server.baseUrl, server.token, { serverId: server.id });
const auth = { state: { kind: 'ok' }, now: 0 } as unknown as WorkspaceMainProps['auth'];

function main(activeId: string | null, autoRoute: AutomationRoute | null = null) {
  return (
    <WorkspaceMain
      api={api}
      socket={socket}
      server={server}
      connection="open"
      auth={auth}
      relayed={false}
      activeId={activeId}
      active={activeId ? session : null}
      autoRoute={autoRoute}
      automations={undefined as never}
      projects={[project]}
      sessions={[session]}
      models={[]}
      commands={{} as WorkspaceMainProps['commands']}
      select={() => undefined}
      openAutomations={() => undefined}
      onOpenMenu={() => undefined}
      onEditServer={() => undefined}
      onNewSession={() => undefined}
      onNewDraft={() => undefined}
      onDraftCreated={() => undefined}
      onSessionChanged={() => undefined}
      onSessionDeleted={() => undefined}
    />
  );
}

const sidebar = (
  <ShellSidebar
    tree={{
      projects: [project],
      workspaces: [workspace],
      sessions: [session],
      prefs: DEFAULT_UI_PREFS.sidebar,
      activeWorkspaceId: 'w1',
      activeSessionId: session.id,
    }}
    footer={{
      prefs: DEFAULT_UI_PREFS.sidebar,
      error: null,
      automationsActive: false,
      onChangePrefs: () => undefined,
      onRefresh: () => undefined,
      onAutomations: () => undefined,
      onAddProject: () => undefined,
      onOpenSettings: () => undefined,
    }}
  />
);

function view(desktop: boolean, mainNode: React.ReactNode) {
  return (
    <WorkspaceView
      desktop={desktop}
      sidebarOpen
      sidebarWidth={300}
      onResizeSidebar={() => undefined}
      drawerOpen
      onOpenDrawer={() => undefined}
      onCloseDrawer={() => undefined}
      rightPanelOpen
      rightPanelWidth={420}
      statusBarVisible
      title="Wire the shell"
      subtitle="Shell Wiring · feat/shell"
      connection="open"
      serverName="Local"
      version="1.2.3"
      sessions={[session]}
      activeWorkspace={workspace}
      rail={
        desktop ? (
          <LeftNavRail
            onOpenAutomations={() => undefined}
            onOpenMemories={() => undefined}
            onOpenSettings={() => undefined}
          />
        ) : undefined
      }
      sidebar={sidebar}
      main={mainNode}
      rightPanel={<div>review-slot</div>}
      onToggleSidebar={() => undefined}
      onToggleRightPanel={() => undefined}
      onOpenPalette={() => undefined}
    />
  );
}

describe('WorkspaceView (live shell)', () => {
  it('desktop: sidebar card, header, review panel and status bar around the session pane', () => {
    const html = renderToStaticMarkup(view(true, main(session.id)));
    expect(html).toContain('Shell Wiring');
    expect(html).toContain('feat/shell');
    expect(html).toContain('Automations');
    expect(html).toContain('review-slot');
    expect(html).toContain('v1.2.3');
    expect(html).toContain('working');
    expect(html).toContain('Wire the shell');
    expect(html).toContain('aria-label="Primary navigation"');
    expect(html).toContain('aria-label="Memories"');
    expect(html).toContain('aria-label="Sidebar"');
  });

  it('shows the empty state when no session is selected', () => {
    const html = renderToStaticMarkup(view(true, main(null)));
    expect(html).toContain('Shell Wiring');
    expect(html).not.toContain('Untitled session');
  });

  it('mobile: drawer carries the sidebar and the shell chrome is omitted', () => {
    const html = renderToStaticMarkup(view(false, main(null)));
    expect(html).toContain('Close menu');
    expect(html).toContain('Shell Wiring');
    expect(html).toContain('w-[92vw] max-w-[480px]');
    expect(html).not.toContain('max-w-[320px]');
    expect(html).not.toContain('review-slot');
    expect(html).not.toContain('v1.2.3');
  });

  it('counts working and attention sessions for the status bar', () => {
    expect(sessionCounts([session, { ...session, id: 'b', attention: 'question' }, { ...session, id: 'c', parent_session_id: 'x' }])).toEqual({
      working: 1,
      needsYou: 1,
    });
  });
});
