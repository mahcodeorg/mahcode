import { useMemo } from 'react';
import type { SidebarPrefs } from '../../api/uiState';
import type { HostSection } from '../../sidebar/hostSections';
import { buildSidebarTree } from '../../sidebar/workspaceTreeModel';
import { HostHeader, type HostHeaderActions } from './HostHeader';
import { SidebarGroups, type SidebarGroupsProps } from './SidebarGroups';

const NOOP_ACTIONS: HostHeaderActions = {
  onToggle: () => undefined,
  onConnect: () => undefined,
  onReconnect: () => undefined,
  onEdit: () => undefined,
  onRemove: () => undefined,
};

/**
 * One host: header plus its project tree. The active host gets full
 * interaction (`activeProps`); other hosts are read-only rows whose clicks
 * switch the active host and open the row.
 */
export function HostSectionView({
  host,
  prefs,
  collapsed,
  hostActions = NOOP_ACTIONS,
  activeWorkspaceId,
  activeSessionId,
  onToggleCollapsed,
  onSelectHostWorkspace,
  onSelectHostSession,
  onOpenInSplit,
  activeProps,
  nowMs,
}: {
  nowMs?: number;
  host: HostSection;
  prefs: SidebarPrefs;
  collapsed: ReadonlySet<string>;
  hostActions?: HostHeaderActions;
  activeWorkspaceId?: string | null;
  activeSessionId?: string | null;
  onToggleCollapsed?: (key: string) => void;
  onSelectHostWorkspace?: (hostId: string, workspaceId: string) => void;
  onSelectHostSession?: (hostId: string, workspaceId: string, sessionId: string) => void;
  onOpenInSplit?: (sessionId: string) => void;
  activeProps?: Partial<SidebarGroupsProps>;
}) {
  const visibleSessions = useMemo(
    () => (prefs.show_archived ? host.sessions : host.sessions.filter((s) => !s.archived_at)),
    [host.sessions, prefs.show_archived],
  );
  const groups = useMemo(
    () => (host.collapsed ? [] : buildSidebarTree(host.projects, host.workspaces, visibleSessions, prefs)),
    [host, visibleSessions, prefs],
  );
  return (
    <section aria-label={`Host ${host.label}`} className="space-y-1" data-host-id={host.id}>
      <HostHeader host={host} actions={hostActions} />
      {host.collapsed ? null : groups.length === 0 ? (
        <div className="px-3 py-2 text-[11px] text-muted">
          {host.canConnect ? 'Not connected' : host.status === 'connected' ? 'No matching workspaces' : (host.error ?? 'Loading…')}
        </div>
      ) : (
        <div>
          <SidebarGroups
            groups={groups}
            collapsed={collapsed}
            showModels={prefs.show_models}
            nowMs={nowMs}
            readOnly={!host.active}
            activeWorkspaceId={host.active ? activeWorkspaceId : null}
            activeSessionId={host.active ? activeSessionId : null}
            onToggleCollapsed={onToggleCollapsed}
            onSelectWorkspace={(workspaceId) => onSelectHostWorkspace?.(host.id, workspaceId)}
            onSelectSession={(workspaceId, sessionId) => onSelectHostSession?.(host.id, workspaceId, sessionId)}
            onOpenInSplit={onOpenInSplit}
            {...activeProps}
          />
        </div>
      )}
    </section>
  );
}
