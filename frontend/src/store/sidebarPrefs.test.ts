import { describe, expect, it } from 'vitest';
import { DEFAULT_UI_PREFS } from '../api/uiState';
import type { UiStateDocument } from '../api/uiState';
import {
  applyUiStateRemote,
  applyUiStateRemotePreservingViewport,
  buildUiStatePatch,
  defaultUiStateDocument,
  isCollapsed,
  toggleCollapsed,
} from './sidebarPrefs';

describe('store/sidebarPrefs (UiPrefs helpers)', () => {
  it('toggles and checks collapsed tree node keys immutably', () => {
    const initial = defaultUiStateDocument().prefs;
    expect(isCollapsed(initial, 'host:h1')).toBe(false);

    const withHost = toggleCollapsed(initial, 'host:h1');
    expect(isCollapsed(withHost, 'host:h1')).toBe(true);
    expect(isCollapsed(initial, 'host:h1')).toBe(false);

    const withProject = toggleCollapsed(withHost, 'project:p1');
    const withWorkspace = toggleCollapsed(withProject, 'workspace:w1');
    expect(withWorkspace.sidebar.collapsed).toEqual(['host:h1', 'project:p1', 'workspace:w1']);
    expect(isCollapsed(withWorkspace, 'project:p1')).toBe(true);
    expect(isCollapsed(withWorkspace, 'workspace:w1')).toBe(true);

    const withoutProject = toggleCollapsed(withWorkspace, 'project:p1');
    expect(withoutProject.sidebar.collapsed).toEqual(['host:h1', 'workspace:w1']);
    expect(isCollapsed(withoutProject, 'project:p1')).toBe(false);
  });

  it('builds a typed PutUiStateRequest patch', () => {
    const req = buildUiStatePatch(3, {
      prefs: {
        sidebar: { sort: 'name', collapsed: ['project:p1'] },
        panels: { sidebar_open: false },
      },
      active_workspace_id: 'ws-2',
    });
    expect(req).toEqual({
      base_revision: 3,
      patch: {
        prefs: {
          sidebar: { sort: 'name', collapsed: ['project:p1'] },
          panels: { sidebar_open: false },
        },
        active_workspace_id: 'ws-2',
      },
    });
  });

  it('applies remote UiStateDocument only when revision is strictly newer', () => {
    const current: UiStateDocument = {
      revision: 4,
      prefs: DEFAULT_UI_PREFS,
      active_workspace_id: 'ws-1',
    };
    const older: UiStateDocument = {
      revision: 3,
      prefs: toggleCollapsed(DEFAULT_UI_PREFS, 'host:h1'),
      active_workspace_id: 'ws-0',
    };
    const same: UiStateDocument = {
      revision: 4,
      prefs: toggleCollapsed(DEFAULT_UI_PREFS, 'host:h2'),
      active_workspace_id: 'ws-2',
    };
    const newer: UiStateDocument = {
      revision: 5,
      prefs: toggleCollapsed(DEFAULT_UI_PREFS, 'workspace:w1'),
      active_workspace_id: 'ws-3',
    };

    expect(applyUiStateRemote(current, older)).toBe(current);
    expect(applyUiStateRemote(current, same)).toBe(current);
    expect(applyUiStateRemote(current, newer)).toBe(newer);
  });

  it('preserves viewport state on live remote ui_state_changed updates', () => {
    const current: UiStateDocument = {
      revision: 4,
      prefs: {
        sidebar: { ...DEFAULT_UI_PREFS.sidebar, sort: 'smart', view: 'projects' },
        panels: {
          sidebar_open: false,
          sidebar_width: 310,
          right_panel_open: true,
          right_panel_tab: 'checks',
          right_panel_width: 500,
          status_bar_visible: false,
          status_bar_hidden: ['model'],
        },
      },
      active_workspace_id: 'ws-desktop',
      pinned_tabs: [{ id: 'pin-1', kind: 'session', ref: 's1' }],
    };
    const remoteOlder: UiStateDocument = {
      ...current,
      revision: 4,
      active_workspace_id: 'ws-phone',
    };
    expect(applyUiStateRemotePreservingViewport(current, remoteOlder)).toBe(current);

    const remoteNewer: UiStateDocument = {
      revision: 5,
      prefs: {
        sidebar: { ...DEFAULT_UI_PREFS.sidebar, sort: 'name', view: 'bots' },
        panels: {
          sidebar_open: true,
          sidebar_width: 240,
          right_panel_open: false,
          right_panel_tab: 'notes',
          right_panel_width: 360,
          status_bar_visible: true,
        },
      },
      active_workspace_id: 'ws-phone',
      pinned_tabs: [{ id: 'pin-2', kind: 'session', ref: 's2' }],
    };

    const merged = applyUiStateRemotePreservingViewport(current, remoteNewer);
    expect(merged.revision).toBe(5);
    expect(merged.active_workspace_id).toBe('ws-desktop');
    expect(merged.prefs.panels).toEqual(current.prefs.panels);
    expect(merged.prefs.sidebar).toEqual(remoteNewer.prefs.sidebar);
    expect(merged.pinned_tabs).toEqual(remoteNewer.pinned_tabs);

    const remoteWithoutPins: UiStateDocument = { ...remoteNewer, revision: 6 };
    delete remoteWithoutPins.pinned_tabs;
    expect(applyUiStateRemotePreservingViewport(current, remoteWithoutPins).pinned_tabs).toEqual(
      current.pinned_tabs,
    );
  });

  it('returns an independent default UiStateDocument', () => {
    const doc = defaultUiStateDocument();
    expect(doc).toEqual({
      revision: 0,
      prefs: DEFAULT_UI_PREFS,
      active_workspace_id: null,
      pinned_tabs: [],
      bot_order: [],
    });
    doc.prefs.sidebar.collapsed.push('project:mutated');
    expect(DEFAULT_UI_PREFS.sidebar.collapsed).toEqual([]);
  });
});
