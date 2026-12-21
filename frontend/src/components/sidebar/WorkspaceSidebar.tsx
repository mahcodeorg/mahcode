import { ChevronDown, ChevronRight, MoreHorizontal, Plus, Search, Server, Trash2, X } from 'lucide-react';
import { useMemo, useState } from 'react';
import type { ProjectRecord, SessionRecord } from '../../api/types';
import type { SidebarPrefs } from '../../api/uiState';
import type { HostInfo, WorkspaceRecord } from '../../api/workspaces';
import { filterHosts, formatHostLabel, shouldShowHostHeaders } from '../../sidebar/multiHost';
import { buildSidebarTree } from '../../sidebar/workspaceTreeModel';
import type { ClickModifiers } from './SessionMiniRow';
import { applyRowClickSelection, EMPTY_SELECTION, type SelectionState } from './selection';
import { pinnedFirst } from './sessionOrder';
import { SidebarOverlays } from './SidebarOverlays';
import type { SidebarActions, SidebarOverlay } from './sidebarActions';
import { WorkspaceCard } from './WorkspaceCard';

export interface SidebarHostEntry {
  info: HostInfo;
  name?: string;
}

export interface WorkspaceSidebarProps {
  hosts?: readonly SidebarHostEntry[];
  projects: readonly ProjectRecord[];
  workspaces: readonly WorkspaceRecord[];
  sessions: readonly SessionRecord[];
  prefs: SidebarPrefs;
  activeWorkspaceId?: string | null;
  activeSessionId?: string | null;
  onSelectWorkspace?: (workspaceId: string) => void;
  onSelectSession?: (workspaceId: string, sessionId: string) => void;
  /** Context-menu actions; without them rows, cards and headers have no menus. */
  actions?: SidebarActions;
  onDropSession?: (sessionId: string, targetWorkspaceId: string) => void;
  onToggleCollapsed?: (key: string) => void;
  onOpenPalette?: () => void;
  onNewWorkspace?: (projectId?: string) => void;
}

/**
 * Scrollable sidebar listing projects, host headers (when >= 2 hosts),
 * collapsible groups, and `WorkspaceCard` entries (§5.2).
 */
export function WorkspaceSidebar({
  hosts,
  projects,
  workspaces,
  sessions,
  prefs,
  activeWorkspaceId = null,
  activeSessionId = null,
  onSelectWorkspace,
  onSelectSession,
  actions,
  onDropSession,
  onToggleCollapsed,
  onOpenPalette,
  onNewWorkspace,
}: WorkspaceSidebarProps) {
  const showHostHeaders = hosts != null && shouldShowHostHeaders(hosts.map((h) => h.info));
  const hostNamesById = new Map<string, string | undefined>();
  if (hosts) {
    for (const entry of hosts) {
      hostNamesById.set(entry.info.id, entry.name);
    }
  }
  const visibleHosts = showHostHeaders
    ? filterHosts(
        hosts.map((h) => h.info),
        prefs.host_filter,
      )
    : [];

  const [overlay, setOverlay] = useState<SidebarOverlay | null>(null);
  const [selection, setSelection] = useState<SelectionState>(EMPTY_SELECTION);

  const collapsedSet = new Set(prefs.collapsed);
  const visibleSessions = useMemo(
    () => (prefs.show_archived ? sessions : sessions.filter((s) => !s.archived_at)),
    [sessions, prefs.show_archived],
  );
  const groups = buildSidebarTree(projects, workspaces, visibleSessions, prefs);
  // Rows in display order, for shift-click ranges.
  const orderedIds = groups.flatMap((g) =>
    collapsedSet.has(g.key) ? [] : g.workspaces.flatMap((n) => pinnedFirst(n.sessions).map((s) => s.id)),
  );
  const selectedSessions = sessions.filter((s) => selection.selected.has(s.id));

  const onSessionClick = (workspaceId: string, sessionId: string, event?: ClickModifiers) => {
    const next = event
      ? applyRowClickSelection(selection, sessionId, orderedIds, event, activeSessionId)
      : null;
    if (next) {
      setSelection(next);
      return;
    }
    if (selection.selected.size > 0) setSelection(EMPTY_SELECTION);
    onSelectSession?.(workspaceId, sessionId);
  };
  const openSessionMenu = (session: SessionRecord, at: { x: number; y: number }) => {
    // Right-clicking outside the selection acts on that row alone.
    if (!selection.selected.has(session.id) && selection.selected.size > 0) setSelection(EMPTY_SELECTION);
    setOverlay({ kind: 'session-menu', session, at });
  };

  return (
    <div className="flex h-full min-h-0 flex-col select-none">
      {/* Fixed top block: search pill + section header */}
      <div className="shrink-0 space-y-2 border-b border-neutral-200/80 px-2.5 pt-2.5 pb-2 dark:border-white/[0.07]">
        <button
          type="button"
          onClick={() => onOpenPalette?.()}
          aria-label="Search workspaces and commands"
          data-sidebar-search
          className="flex w-full items-center gap-2 rounded-lg border border-neutral-200 bg-white px-2.5 py-1.5 text-left text-[12px] text-neutral-500 transition-colors hover:border-neutral-300 hover:text-neutral-700 dark:border-white/10 dark:bg-[#1f1f1f] dark:text-neutral-400 dark:hover:border-white/20 dark:hover:text-neutral-200"
        >
          <Search size={13} className="shrink-0" />
          <span className="min-w-0 flex-1 truncate">Search…</span>
          <kbd className="shrink-0 rounded bg-neutral-100 px-1.5 py-0.5 font-mono text-[10px] text-neutral-500 dark:bg-white/10 dark:text-neutral-400">
            ⌘K
          </kbd>
        </button>

        <div className="flex items-center justify-between px-0.5">
          <span className="text-[11px] font-semibold tracking-wider text-neutral-500 uppercase dark:text-neutral-400">
            Projects
          </span>
          <button
            type="button"
            onClick={() => onNewWorkspace?.()}
            aria-label="New workspace"
            title="New workspace"
            className="flex h-5 w-5 items-center justify-center rounded text-neutral-500 transition-colors hover:bg-neutral-200/70 hover:text-neutral-800 dark:text-neutral-400 dark:hover:bg-white/10 dark:hover:text-neutral-100"
          >
            <Plus size={13} />
          </button>
        </div>
      </div>

      {selection.selected.size > 0 && actions ? (
        <div
          role="toolbar"
          aria-label="Selected sessions"
          className="flex shrink-0 items-center gap-1.5 border-b border-neutral-200/80 bg-sky-50 px-2.5 py-1.5 text-[12px] text-neutral-700 dark:border-white/[0.07] dark:bg-sky-400/10 dark:text-neutral-200"
        >
          <span className="min-w-0 flex-1 truncate">{selection.selected.size} selected</span>
          <button
            type="button"
            onClick={() => setOverlay({ kind: 'bulk-delete' })}
            className="flex items-center gap-1 rounded px-1.5 py-0.5 text-red-600 hover:bg-red-500/10 dark:text-red-400"
          >
            <Trash2 size={12} /> Delete
          </button>
          <button
            type="button"
            aria-label="Clear selection"
            title="Clear selection"
            onClick={() => setSelection(EMPTY_SELECTION)}
            className="flex h-5 w-5 items-center justify-center rounded hover:bg-neutral-200/70 dark:hover:bg-white/10"
          >
            <X size={12} />
          </button>
        </div>
      ) : null}

      {/* Scrollable tree */}
      <nav aria-label="Workspaces" className="min-h-0 flex-1 overflow-y-auto px-2 py-2">
        {visibleHosts.length > 0 ? (
          <div
            aria-label="Connected hosts"
            className="mb-2 space-y-1 border-b border-neutral-200/60 pb-2 dark:border-white/[0.06]"
          >
            {visibleHosts.map((host) => {
              const formatted = formatHostLabel(host, hostNamesById.get(host.id));
              return (
                <div
                  key={host.id}
                  className="flex items-center gap-1.5 px-1.5 py-0.5 text-[11px] text-neutral-600 dark:text-neutral-300"
                >
                  <Server size={11} className="shrink-0 text-neutral-400 dark:text-neutral-500" />
                  <span className="min-w-0 truncate font-medium">{formatted.label}</span>
                  {formatted.detail ? (
                    <span className="min-w-0 truncate text-neutral-400 dark:text-neutral-500">
                      {formatted.detail}
                    </span>
                  ) : null}
                </div>
              );
            })}
          </div>
        ) : null}

        {groups.length === 0 ? (
          <div className="px-2 py-8 text-center text-[12px] text-neutral-500 dark:text-neutral-400">
            No matching workspaces
          </div>
        ) : (
          <div className="space-y-3">
            {groups.map((group) => {
              const isCollapsed = collapsedSet.has(group.key);
              const projectId = group.project?.id;
              return (
                <section key={group.key} aria-label={group.label} className="space-y-1">
                  <div className="group/header flex items-center gap-1 px-1">
                    <button
                      type="button"
                      aria-expanded={!isCollapsed}
                      onClick={() => onToggleCollapsed?.(group.key)}
                      className="flex min-w-0 flex-1 items-center gap-1 rounded px-0.5 py-0.5 text-left text-[11px] font-medium text-neutral-600 transition-colors hover:text-neutral-900 dark:text-neutral-400 dark:hover:text-neutral-200"
                    >
                      {isCollapsed ? (
                        <ChevronRight size={12} className="shrink-0" />
                      ) : (
                        <ChevronDown size={12} className="shrink-0" />
                      )}
                      <span className="min-w-0 flex-1 truncate">{group.label}</span>
                      <span className="shrink-0 text-[10px] text-neutral-400 dark:text-neutral-500">
                        {group.workspaces.length}
                      </span>
                    </button>
                    {group.project && actions ? (
                      <button
                        type="button"
                        onClick={(e) => {
                          const rect = e.currentTarget.getBoundingClientRect();
                          setOverlay({ kind: 'project-menu', project: group.project!, at: { x: rect.left, y: rect.bottom + 2 } });
                        }}
                        aria-label={`${group.label} actions`}
                        title={`${group.label} actions`}
                        className="flex h-5 w-5 shrink-0 items-center justify-center rounded text-neutral-500 opacity-0 transition-opacity group-hover/header:opacity-100 hover:bg-neutral-200/70 hover:text-neutral-800 focus:opacity-100 dark:text-neutral-400 dark:hover:bg-white/10 dark:hover:text-neutral-100"
                      >
                        <MoreHorizontal size={12} />
                      </button>
                    ) : null}
                    {projectId != null ? (
                      <button
                        type="button"
                        onClick={() => onNewWorkspace?.(projectId)}
                        aria-label={`New workspace in ${group.label}`}
                        title={`New workspace in ${group.label}`}
                        className="flex h-5 w-5 shrink-0 items-center justify-center rounded text-neutral-500 opacity-0 transition-opacity group-hover/header:opacity-100 hover:bg-neutral-200/70 hover:text-neutral-800 focus:opacity-100 dark:text-neutral-400 dark:hover:bg-white/10 dark:hover:text-neutral-100"
                      >
                        <Plus size={12} />
                      </button>
                    ) : null}
                  </div>

                  {!isCollapsed ? (
                    <div className="space-y-1">
                      {group.workspaces.map((node) => (
                        <WorkspaceCard
                          key={node.workspace.id}
                          workspace={node.workspace}
                          sessions={node.sessions}
                          state={node.state}
                          selected={node.workspace.id === activeWorkspaceId}
                          activeSessionId={activeSessionId}
                          showModels={prefs.show_models}
                          onSelectWorkspace={onSelectWorkspace}
                          onSelectSession={onSessionClick}
                          multiSelectedIds={selection.selected}
                          onOpenSessionMenu={actions ? openSessionMenu : undefined}
                          onOpenWorkspaceMenu={
                            actions ? (workspace, at) => setOverlay({ kind: 'workspace-menu', workspace, at }) : undefined
                          }
                          onDropSession={onDropSession}
                        />
                      ))}
                    </div>
                  ) : null}
                </section>
              );
            })}
          </div>
        )}
      </nav>
      {actions ? (
        <SidebarOverlays
          overlay={overlay}
          actions={actions}
          workspaces={workspaces}
          selectedSessions={selectedSessions}
          onOpen={setOverlay}
          onClose={() => {
            if (overlay?.kind === 'bulk-delete') setSelection(EMPTY_SELECTION);
            setOverlay(null);
          }}
        />
      ) : null}
    </div>
  );
}
