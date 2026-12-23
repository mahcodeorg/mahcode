import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it, vi } from 'vitest';
import { DEFAULT_UI_PREFS } from '../../api/uiState';
import { buildHostSections } from '../../sidebar/hostSections';
import { IDLE_HOST } from '../../store/hosts';
import { hostInfo, project, session, workspace } from '../../testutil/hostFixtures';
import type { HostShell } from '../../workspace/useHostShell';
import type { UiStateSync } from '../../workspace/useUiStateSync';
import { WorkspaceSidebarPane } from './WorkspaceSidebarPane';

const noop = vi.fn();

const hostShellWithSections: HostShell = {
  sections: buildHostSections({
    servers: [
      { id: 'a', name: 'Laptop', baseUrl: 'http://127.0.0.1:4040' },
      { id: 'b', name: 'Studio', baseUrl: 'http://studio:4040' },
    ],
    activeId: 'a',
    active: {
      projects: [project('p1', 'alpha')],
      workspaces: [workspace('w1', 'p1', 'alpha-main')],
      sessions: [session('s1', 'p1', 'w1', 'Active session')],
      connection: 'open',
    },
    snapshots: {
      b: {
        ...IDLE_HOST,
        status: 'open',
        loaded: true,
        info: hostInfo('hb', { hostname: 'studio.tailnet' }),
        projects: [project('p2', 'beta')],
        workspaces: [workspace('w2', 'p2', 'beta-main')],
        sessions: [session('s2', 'p2', 'w2', 'Remote session')],
      },
    },
    activeInfo: hostInfo('ha', { is_local_request: true }),
    probes: {},
    authOf: () => ({ kind: 'ok' }) as never,
    collapsed: new Set(),
  }),
  actions: {
    onToggle: noop,
    onConnect: noop,
    onReconnect: noop,
    onEdit: noop,
    onRemove: noop,
  },
  onSelectHostSession: noop,
  onSelectHostWorkspace: noop,
  summary: { reachable: 2, total: 2, activeLabel: 'Laptop' } as HostShell['summary'],
};

const baseProps = {
  hostShell: hostShellWithSections,
  serverTabs: {
    tabs: [
      {
        id: 'a',
        name: 'Laptop',
        relay: false,
        active: true,
        status: 'connected' as const,
        shortcut: 1,
        title: 'Laptop — ⌘1 · connected',
      },
      {
        id: 'b',
        name: 'Studio',
        relay: true,
        active: false,
        status: 'idle' as const,
        shortcut: 2,
        title: 'Studio — ⌘2 · status unknown · via relay',
      },
    ],
    mac: true,
    probes: {},
  },
  switchable: true,
  ui: { prefs: DEFAULT_UI_PREFS, update: noop } as unknown as UiStateSync,
  projects: [project('p1', 'alpha')],
  workspaces: [workspace('w1', 'p1', 'alpha-main')],
  sessions: [session('s1', 'p1', 'w1', 'Active session')],
  activeWorkspaceId: 'w1',
  activeSessionId: 's1',
  error: null,
  sidebarActions: {} as never,
  actions: {
    openWorkspace: noop,
    openSession: noop,
    moveSession: noop,
    openNewWorkspace: noop,
  },
  selectServer: noop,
  onAddServer: noop,
  onPair: noop,
  onManage: noop,
  onOpenPalette: noop,
  onRefresh: noop,
  onAddProject: noop,
};

describe('WorkspaceSidebarPane', () => {
  it('renders ServerTabs on desktop with no HostAddRow or stacked hostSections', () => {
    const html = renderToStaticMarkup(<WorkspaceSidebarPane {...baseProps} desktop />);

    expect(html).toContain('aria-label="All servers · Laptop"');
    expect(html).not.toContain('data-host-id=');
    expect(html).not.toContain('Remote session');
    expect(html).not.toContain('Add server…');
    expect(html).toContain('alpha');
    expect(html).toContain('Active session');
  });

  it('renders ServerTabs when desktop prop is omitted', () => {
    const html = renderToStaticMarkup(<WorkspaceSidebarPane {...baseProps} />);

    expect(html).toContain('aria-label="All servers · Laptop"');
    expect(html).not.toContain('data-host-id=');
    expect(html).not.toContain('Remote session');
    expect(html).toContain('Active session');
  });

  it('renders ServerTabs on mobile when switchable, without stacked hostSections', () => {
    const html = renderToStaticMarkup(<WorkspaceSidebarPane {...baseProps} desktop={false} />);

    expect(html).toContain('aria-label="All servers · Laptop"');
    expect(html).not.toContain('data-host-id=');
    expect(html).not.toContain('Remote session');
    expect(html).not.toContain('Add server…');
    expect(html).toContain('Active session');
  });

  it('omits ServerTabs when not switchable', () => {
    const html = renderToStaticMarkup(<WorkspaceSidebarPane {...baseProps} switchable={false} />);

    expect(html).not.toContain('aria-label="All servers · Laptop"');
    expect(html).not.toContain('data-host-id=');
    expect(html).toContain('Active session');
  });
});
