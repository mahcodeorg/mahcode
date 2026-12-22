import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';
import { ApiClient } from '../../api/http';
import type { SessionRecord } from '../../api/types';
import { MahcodeSocket } from '../../api/ws';
import { createDefaultSessionLayout, createEmptyLayout } from '../../layout/model';
import type { ServerConfig } from '../../store/servers';
import { openSessionOp } from '../../workspace/layoutOps';
import type { WorkspaceLayoutApi } from '../../workspace/useWorkspaceLayout';
import { WorkspaceMain, type WorkspaceMainProps } from './WorkspaceMain';

const server: ServerConfig = { id: 'srv', name: 'Local', baseUrl: 'http://127.0.0.1:4040', token: 't' };
const rec = (id: string, title: string): SessionRecord => ({
  id,
  project_id: 'p1',
  workspace_id: 'w1',
  parent_session_id: null,
  agent: 'coder',
  title,
  status: 'idle',
  created_at: '2026-12-20T19:00:00Z',
  updated_at: '2026-12-20T19:55:00Z',
});
const a = rec('11111111-1111-4111-8111-111111111111', 'Alpha task');
const b = rec('22222222-2222-4222-8222-222222222222', 'Beta task');

const noop = () => undefined;
function shellFor(layout: WorkspaceLayoutApi['layout']): WorkspaceLayoutApi {
  return {
    workspaceId: 'w1',
    layout,
    ready: true,
    focusedSessionId: b.id,
    openSession: noop,
    openTerminal: noop,
    activateTab: noop,
    focusGroup: noop,
    closeTab: noop,
    closeFocused: noop,
    closeSession: noop,
    reopenClosed: noop,
    splitFocused: noop,
    splitTab: noop,
    reorderTab: noop,
    setRatio: noop,
    cycleGroup: noop,
    cycleTab: noop,
  };
}

function render(
  layout: WorkspaceLayoutApi['layout'],
  desktop: boolean,
  extra?: Partial<WorkspaceMainProps>,
) {
  const props = {
    api: new ApiClient(server),
    socket: new MahcodeSocket(server.baseUrl, server.token, { serverId: server.id }),
    server,
    connection: 'open',
    auth: { state: { kind: 'ok' }, now: 0 },
    relayed: false,
    activeId: b.id,
    active: b,
    autoRoute: null,
    automations: undefined as never,
    projects: [],
    sessions: [a, b],
    models: [],
    commands: {} as WorkspaceMainProps['commands'],
    select: noop,
    openAutomations: noop,
    onOpenMenu: noop,
    onEditServer: noop,
    onNewSession: noop,
    onNewDraft: noop,
    onDraftCreated: noop,
    onSessionChanged: noop,
    onSessionDeleted: noop,
    layout: shellFor(layout),
    desktop,
    ...extra,
  } as WorkspaceMainProps;
  return renderToStaticMarkup(<WorkspaceMain {...props} />);
}

describe('WorkspaceMain tabs and splits', () => {
  const split = openSessionOp(b.id, { tabId: 't2', groupId: 'g2' }, { split: true })(createDefaultSessionLayout(a.id, 't1', 'g1'));

  it('desktop: renders one tab group (with its pane) per split group', () => {
    const html = render(split, true);
    expect(html.match(/data-group-id="/g)).toHaveLength(2);
    expect(html).toContain('role="separator"');
    expect(html).toContain('Alpha task');
    expect(html).toContain('Beta task');
  });

  it('mobile: only the focused group is shown, without a separator', () => {
    const html = render(split, false);
    expect(html.match(/data-group-id="/g)).toHaveLength(1);
    expect(html).not.toContain('role="separator"');
    expect(html).toContain('data-group-id="g2"');
  });

  it('desktop: keeps TabStrip visible when layout tabs are empty but pinned tabs exist', () => {
    const empty = createEmptyLayout('g1');
    const html = render(empty, true, {
      pinnedTabsShell: {
        items: [{ id: 'pin:session:a', kind: 'session', ref: a.id, title: 'Manager' }],
        onActivate: noop,
        onUnpin: noop,
        onPinSession: noop,
        onReorder: noop,
      },
    });
    expect(html).toContain('role="tablist"');
    expect(html).toContain('data-pinned="true"');
    expect(html).toContain('Alpha task');
    expect(html).toContain('No open tab');
  });

  it('mobile: falls back to SessionPane when layout tabs are empty even if pinned tabs exist', () => {
    const empty = createEmptyLayout('g1');
    const html = render(empty, false, {
      pinnedTabsShell: {
        items: [{ id: 'pin:session:a', kind: 'session', ref: a.id, title: 'Manager' }],
        onActivate: noop,
        onUnpin: noop,
        onPinSession: noop,
        onReorder: noop,
      },
    });
    expect(html).not.toContain('role="tablist"');
    expect(html).not.toContain('No open tab');
  });
});
