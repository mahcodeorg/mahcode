import { describe, expect, it } from 'vitest';
import type { ClientCommand, ServerMessage, SystemEvent } from './types';
import type {
  HostInfo,
  HostPlatform,
  WorkspaceKind,
  WorkspaceRecord,
  WorkspaceSetupState,
} from './workspaces';
import {
  SESSION_UI_STATE_PRIORITY,
  UNREAD_ELIGIBLE_STATUSES,
  WATCH_DEBOUNCE_MS,
  WATCH_MAX_SESSIONS,
  workspaceRoutes,
} from './workspaces';
import type {
  LayoutDocument,
  RightPanelTab,
  SidebarGroupBy,
  SidebarSessionFilter,
  SidebarSort,
  TabKind,
  UiStateDocument,
} from './uiState';
import {
  DEFAULT_UI_PREFS,
  LAYOUT_LIMITS,
  UI_SYNC_DEBOUNCE_MS,
  UI_SYNC_INLINE_MAX_BYTES,
  uiStateRoutes,
} from './uiState';

import hostFixture from '../test/fixtures/workspaces/host.json';
import workspacesFixture from '../test/fixtures/workspaces/workspaces.json';
import uiStateFixture from '../test/fixtures/uiState/uiState.json';
import layoutFixture from '../test/fixtures/uiState/layout.json';

function asPlatform(value: string): HostPlatform {
  expect(['linux', 'macos', 'windows']).toContain(value);
  return value as HostPlatform;
}

function asWorkspaceKind(value: string): WorkspaceKind {
  expect(['primary', 'managed', 'external']).toContain(value);
  return value as WorkspaceKind;
}

function asSetupState(value: string): WorkspaceSetupState {
  expect(['none', 'running', 'ok', 'failed']).toContain(value);
  return value as WorkspaceSetupState;
}

function asTabKind(value: string): TabKind {
  expect(['session', 'terminal', 'diff', 'file']).toContain(value);
  return value as TabKind;
}

describe('E0a API contract fixtures', () => {
  it('type-checks host and workspace fixtures against contract types', () => {
    const host = {
      ...hostFixture,
      platform: asPlatform(hostFixture.platform),
    } satisfies HostInfo;
    expect(host.id).toBe('host-linux-local');
    expect(host.is_local_request).toBe(true);

    const workspaces = workspacesFixture.map((w) => ({
      ...w,
      kind: asWorkspaceKind(w.kind),
      setup_state: asSetupState(w.setup_state),
    })) satisfies WorkspaceRecord[];
    expect(workspaces).toHaveLength(2);
    expect(workspaces[0]!.kind).toBe('primary');
    expect(workspaces[1]!.parent_workspace_id).toBe('ws-primary-1');
  });

  it('type-checks uiState and layout fixtures against contract types', () => {
    const state = {
      ...uiStateFixture,
      prefs: {
        sidebar: {
          ...uiStateFixture.prefs.sidebar,
          group_by: uiStateFixture.prefs.sidebar.group_by as SidebarGroupBy,
          sort: uiStateFixture.prefs.sidebar.sort as SidebarSort,
          filter: uiStateFixture.prefs.sidebar.filter as SidebarSessionFilter,
        },
        panels: {
          ...uiStateFixture.prefs.panels,
          right_panel_tab: uiStateFixture.prefs.panels.right_panel_tab as RightPanelTab,
        },
      },
    } satisfies UiStateDocument;
    expect(state.revision).toBe(3);
    expect(state.active_workspace_id).toBe('ws-primary-1');

    const tabs = Object.fromEntries(
      Object.entries(layoutFixture.layout.tabs).map(([id, tab]) => [
        id,
        { ...tab, kind: asTabKind(tab.kind) },
      ]),
    );
    const doc = {
      ...layoutFixture,
      layout: {
        ...layoutFixture.layout,
        tabs,
        root: {
          ...layoutFixture.layout.root,
          dir: layoutFixture.layout.root.dir as 'row' | 'column',
          type: 'split' as const,
          a: { type: 'leaf' as const, group_id: layoutFixture.layout.root.a.group_id },
          b: { type: 'leaf' as const, group_id: layoutFixture.layout.root.b.group_id },
        },
      },
    } satisfies LayoutDocument;
    expect(doc.revision).toBe(2);
    expect(doc.layout?.active_group_id).toBe('grp-1');
  });

  it('builds expected workspace and uiState routes', () => {
    expect(workspaceRoutes.host()).toBe('/api/host');
    expect(workspaceRoutes.list('p/1', { include_external: true })).toBe(
      '/api/projects/p%2F1/workspaces?include_external=true',
    );
    expect(workspaceRoutes.remove('ws 1', { force: true, delete_sessions: false })).toBe(
      '/api/workspaces/ws%201?force=true&delete_sessions=false',
    );
    expect(workspaceRoutes.sessionRead('s1')).toBe('/api/sessions/s1/read');
    expect(uiStateRoutes.uiState()).toBe('/api/ui-state');
    expect(uiStateRoutes.layout('ws-1')).toBe('/api/workspaces/ws-1/layout');
  });

  it('pins constants and SystemEvent / WS watch protocol extensions', () => {
    expect(WATCH_MAX_SESSIONS).toBe(8);
    expect(WATCH_DEBOUNCE_MS).toBe(50);
    expect(UI_SYNC_DEBOUNCE_MS).toBe(300);
    expect(UI_SYNC_INLINE_MAX_BYTES).toBe(32 * 1024);
    expect(LAYOUT_LIMITS.maxGroups).toBe(16);
    expect(DEFAULT_UI_PREFS.sidebar.group_by).toBe('project');
    expect(SESSION_UI_STATE_PRIORITY[0]).toBe('needs-you');
    expect(UNREAD_ELIGIBLE_STATUSES).toContain('completed');

    const cmd: ClientCommand = { command: 'watch', session_ids: ['s1', 's2'] };
    const reply: ServerMessage = { kind: 'watching', session_ids: ['s1', 's2'] };
    const event: SystemEvent = { type: 'ui_state_changed', revision: 1 };
    expect(cmd.command).toBe('watch');
    expect(reply.kind).toBe('watching');
    expect(event.type).toBe('ui_state_changed');
  });
});
