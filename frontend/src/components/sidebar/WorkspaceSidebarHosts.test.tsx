import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';
import { DEFAULT_UI_PREFS } from '../../api/uiState';
import { buildHostSections } from '../../sidebar/hostSections';
import { IDLE_HOST } from '../../store/hosts';
import { hostInfo, project, session, workspace } from '../../testutil/hostFixtures';
import { WorkspaceSidebar } from './WorkspaceSidebar';

const sections = buildHostSections({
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
});

const render = (hostSections = sections) =>
  renderToStaticMarkup(
    <WorkspaceSidebar
      hostSections={hostSections}
      projects={[]}
      workspaces={[]}
      sessions={[]}
      prefs={DEFAULT_UI_PREFS.sidebar}
      activeWorkspaceId="w1"
      activeSessionId="s1"
    />,
  );

describe('WorkspaceSidebar with two hosts', () => {
  it('renders two host headers with each host nesting its own projects', () => {
    const html = render();
    expect(html.match(/data-host-id=/g)).toHaveLength(2);
    expect(html).toContain('Local Linux');
    expect(html).toContain('Studio');
    expect(html).toContain('studio.tailnet');
    const [first, second] = html.split('data-host-id="b"');
    expect(first).toContain('alpha');
    expect(first).toContain('Active session');
    expect(first).not.toContain('beta');
    expect(second).toContain('beta');
    expect(second).toContain('Remote session');
  });

  it('hides the tree of a collapsed host but keeps its header', () => {
    const html = render(sections.map((s) => (s.id === 'b' ? { ...s, collapsed: true } : s)));
    expect(html).toContain('Studio');
    expect(html).not.toContain('Remote session');
  });
});
