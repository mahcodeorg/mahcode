import { useMemo } from 'react';
import type { ProjectRecord, SessionRecord } from '../../api/types';
import type { WorkspaceRecord } from '../../api/workspaces';
import type { HostShell } from '../../workspace/useHostShell';
import type { WorkspaceLayoutApi } from '../../workspace/useWorkspaceLayout';
import { buildPaletteItems } from '../palette/buildPaletteItems';

interface Input {
  projects: ProjectRecord[];
  workspaces: WorkspaceRecord[];
  sessions: SessionRecord[];
  hostShell: HostShell;
  desktop: boolean;
  activeWorkspaceId: string | null;
  layoutShell: WorkspaceLayoutApi | null;
  actions: {
    openWorkspace: (id: string) => void;
    openSession: (sessionId: string, workspaceId: string | null) => void;
    openNewWorkspace: (projectId?: string) => void;
  };
  switchHost: (hostId: string) => void;
  toggleSidebar: () => void;
  toggleRightPanel: () => void;
  openSettings: () => void;
}

/** ⌘K items: the active host (split-aware) plus every other configured host. */
export function useShellPalette(i: Input) {
  const { projects, workspaces, sessions, hostShell, desktop, activeWorkspaceId, layoutShell, actions } = i;
  const { summary } = hostShell;
  return useMemo(
    () =>
      buildPaletteItems({
        projects,
        workspaces,
        sessions: sessions.filter((s) => !s.parent_session_id),
        activeHostLabel: summary.activeLabel,
        otherHosts: summary.others,
        onSelectHostWorkspace: hostShell.onSelectHostWorkspace,
        onSelectHostSession: hostShell.onSelectHostSession,
        onSwitchHost: i.switchHost,
        onSelectWorkspace: (id) => actions.openWorkspace(id),
        onSelectSession: (id, workspaceId, openInSplit) => {
          if (openInSplit && desktop && workspaceId === activeWorkspaceId) layoutShell?.openSession(id, { split: true });
          actions.openSession(id, workspaceId);
        },
        onSelectProject: (projectId) => {
          const own = workspaces.filter((w) => w.project_id === projectId);
          const target = own.find((w) => w.kind === 'primary') ?? own[0];
          if (target) actions.openWorkspace(target.id);
        },
        onNewWorkspace: () => actions.openNewWorkspace(),
        onToggleSidebar: i.toggleSidebar,
        onToggleRightPanel: desktop ? i.toggleRightPanel : undefined,
        onOpenSettings: i.openSettings,
      }),
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [projects, sessions, workspaces, summary, hostShell.onSelectHostWorkspace, hostShell.onSelectHostSession, actions, i.switchHost, i.toggleSidebar, i.toggleRightPanel, i.openSettings, desktop, layoutShell, activeWorkspaceId],
  );
}
