import { useNow } from '../../lib/useNow';
import { paletteKeys } from '../../lib/keyNames';
import { clsx } from 'clsx';
import { Merge, Plus, Search, Server, Trash2, X } from 'lucide-react';
import { useMemo, useState } from 'react';
import type { BotView } from '../../api/bots';
import type { CombineJobView, StartCombineRequest } from '../../api/combine';
import type { ProjectRecord, SessionRecord } from '../../api/types';
import type { SidebarPrefs, SidebarView } from '../../api/uiState';
import type { HostInfo, WorkspaceRecord } from '../../api/workspaces';
import { filterHosts, formatHostLabel, shouldShowHostHeaders } from '../../sidebar/multiHost';
import { buildSidebarTree } from '../../sidebar/workspaceTreeModel';
import { checkCombineEligibility } from '../../workspace/combineEligibility';
import { botsOfKind, personalProjects } from '../bots/personalProjects';
import { BotsSidebarView, botsTabIndicator } from './BotsSidebarView';
import { CombineJobsBanner } from './CombineJobsBanner';
import type { ClickModifiers } from './SessionMiniRow';
import { applyRowClickSelection, EMPTY_SELECTION, type SelectionState } from './selection';
import { stepMove, type OrderMove } from '../../sidebar/order';
import { planWorkspaceMove } from '../../sidebar/workspaceOrder';
import { workspaceSiblings } from './workspaceSiblings';
import { pinnedFirst } from './sessionOrder';
import { SidebarOverlays } from './SidebarOverlays';
import type { ProjectOrderChange, SidebarActions, SidebarOverlay } from './sidebarActions';
import { HostSectionView } from './HostSectionView';
import type { HostHeaderActions } from './HostHeader';
import { SidebarGroups } from './SidebarGroups';
import type { HostSection } from '../../sidebar/hostSections';

export interface SidebarHostEntry {
  info: HostInfo;
  name?: string;
}

export interface WorkspaceSidebarProps {
  hosts?: readonly SidebarHostEntry[];
  /** One section per configured host (>= 2): headers with projects nested underneath. */
  hostSections?: readonly HostSection[];
  hostActions?: HostHeaderActions;
  /** Click on a row of another host: switch to it, then open. */
  onSelectHostWorkspace?: (hostId: string, workspaceId: string) => void;
  onSelectHostSession?: (hostId: string, workspaceId: string, sessionId: string) => void;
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
  onOpenInSplit?: (sessionId: string) => void;
  /** Sidebar pref patch; a project drag switches `sort` to manual. */
  onChangePrefs?: (patch: Partial<SidebarPrefs>) => void;
  /** Project Bots grouped by project id. */
  botsByProject?: ReadonlyMap<string, readonly BotView[]>;
  runningManagedByBot?: ReadonlyMap<string, number>;
  /** The Bots view's user-defined order and how to change it. */
  botOrder?: readonly string[];
  onMoveBot?: (move: OrderMove, known: string[]) => void;
  managedSessionsByBot?: ReadonlyMap<string, readonly SessionRecord[]>;
  compactingSessionIds?: ReadonlySet<string>;
  botSessionIds?: ReadonlySet<string>;
  botSessionsById?: ReadonlyMap<string, SessionRecord>;
  combineJobs?: readonly CombineJobView[];
  lockedSessionIds?: ReadonlySet<string>;
  onCombineSessions?: (req: StartCombineRequest) => Promise<unknown>;
  onResumeCombine?: (jobId: string) => void;
  onCancelCombine?: (jobId: string) => void;
  onSelectBot?: (bot: BotView) => void;
  onSelectManagedSession?: (session: SessionRecord) => void;
  onCreateBot?: (projectId: string) => void;
  onCreatePersonalBot?: () => void;
  onNewSession?: (projectId: string) => void;
}

/**
 * Scrollable sidebar listing projects, host headers (when >= 2 hosts),
 * collapsible groups, and `WorkspaceCard` entries (§5.2).
 */
export function WorkspaceSidebar({
  hosts,
  hostSections,
  hostActions,
  onSelectHostWorkspace,
  onSelectHostSession,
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
  onOpenInSplit,
  onChangePrefs,
  botsByProject,
  runningManagedByBot,
  botOrder,
  onMoveBot,
  managedSessionsByBot,
  compactingSessionIds,
  botSessionIds,
  botSessionsById,
  combineJobs,
  lockedSessionIds,
  onCombineSessions,
  onResumeCombine,
  onCancelCombine,
  onSelectBot,
  onSelectManagedSession,
  onCreateBot,
  onCreatePersonalBot,
  onNewSession,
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

  const sidebarView: SidebarView =
    prefs.view === 'bots' || prefs.view === 'personal' ? prefs.view : 'projects';
  const botsView = sidebarView !== 'projects';
  const tabIndicators = useMemo(() => {
    const of = (personal: boolean) =>
      botsTabIndicator(botsOfKind(botsByProject, personal), runningManagedByBot, compactingSessionIds);
    return { projects: null, bots: of(false), personal: of(true) };
  }, [botsByProject, runningManagedByBot, compactingSessionIds]);
  const ownedProjects = useMemo(
    () => personalProjects([...(botsByProject?.values() ?? [])].flat()),
    [botsByProject],
  );

  // One clock for every row's "5m ago"; display only, never ordering.
  const nowMs = useNow();
  const [overlay, setOverlay] = useState<SidebarOverlay | null>(null);
  const [selection, setSelection] = useState<SelectionState>(EMPTY_SELECTION);

  const collapsedSet = new Set(prefs.collapsed);
  const visibleSessions = useMemo(
    () => (prefs.show_archived ? sessions : sessions.filter((s) => !s.archived_at)),
    [sessions, prefs.show_archived],
  );
  // Decorate sessions with live combine job status so sidebar rows reflect locked/paused states immediately.
  const displaySessions = useMemo(() => {
    if (!combineJobs || combineJobs.length === 0) return visibleSessions;
    const bySid = new Map<string, CombineJobView>();
    for (const job of combineJobs) {
      if (job.status === 'done') continue;
      for (const sid of job.session_ids) bySid.set(sid, job);
    }
    if (bySid.size === 0) return visibleSessions;
    return visibleSessions.map((s) => {
      const job = bySid.get(s.id);
      if (!job) return s;
      return {
        ...s,
        activity: 'combining' as const,
        combining: {
          job_id: job.job_id,
          stage: job.status,
          completed: job.completed,
          total: job.total,
          status: job.status,
          error: job.error,
        },
      };
    });
  }, [visibleSessions, combineJobs]);
  const groups = buildSidebarTree(projects, workspaces, displaySessions, prefs);
  // Rows in display order, for shift-click ranges.
  const orderedIds = groups.flatMap((g) =>
    collapsedSet.has(g.key) ? [] : g.workspaces.flatMap((n) => pinnedFirst(n.sessions).map((s) => s.id)),
  );
  const selectedSessions = sessions.filter((s) => selection.selected.has(s.id));
  const combineEligibility = useMemo(
    () =>
      selection.selected.size >= 2
        ? checkCombineEligibility(
            selectedSessions.map((s) => s.id),
            sessions,
            botSessionIds,
            lockedSessionIds,
          )
        : null,
    [selection.selected.size, selectedSessions, sessions, botSessionIds, lockedSessionIds],
  );

  // Workspaces can be arranged within their project under the manual sort.
  const arrangeable = actions != null && prefs.group_by === 'project' && prefs.sort === 'manual';
  const moveWorkspace = arrangeable
    ? (move: OrderMove) => {
        const projectId = workspaces.find((w) => w.id === move.id)?.project_id;
        const own = workspaces.filter((w) => w.project_id === projectId);
        actions.workspace.reorder(planWorkspaceMove(own, move));
      }
    : undefined;
  const reorderProjects = actions
    ? (changes: readonly ProjectOrderChange[]) => {
        if (prefs.sort !== 'manual') onChangePrefs?.({ sort: 'manual' });
        actions.project.reorder(changes);
      }
    : undefined;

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
      {/* Fixed top block: Projects | Bots switcher with search + new workspace */}
      <div className="shrink-0 border-b border-border px-2.5 py-2 min-[900px]:px-2">
        <div className="flex items-center justify-between gap-2 px-0.5 min-[900px]:px-0">
          <div
            role="tablist"
            aria-label="Sidebar view"
            className="inline-flex items-center rounded-lg bg-fg/[0.06] p-0.5"
          >
            {(['projects', 'bots', 'personal'] as const).map((tab) => {
              const active = sidebarView === tab;
              const label = { projects: 'Projects', bots: 'Bots', personal: 'Personal' }[tab];
              const indicator = active ? null : tabIndicators[tab];
              return (
                <button
                  key={tab}
                  type="button"
                  role="tab"
                  aria-selected={active}
                  onClick={() => {
                    if (!active) onChangePrefs?.({ view: tab });
                  }}
                  className={clsx(
                    'relative inline-flex items-center gap-1.5 rounded-md px-2.5 py-0.5 text-[11px] font-medium transition-colors outline-none focus-visible:ring-2 focus-visible:ring-accent/60',
                    active
                      ? 'bg-panel text-fg shadow-xs ring-1 ring-inset ring-fg/[0.08]'
                      : 'text-muted hover:text-fg',
                  )}
                >
                  <span>{label}</span>
                  {indicator ? (
                    <span
                      aria-hidden="true"
                      data-testid={`${tab}-tab-indicator`}
                      className={clsx(
                        'h-1.5 w-1.5 rounded-full',
                        indicator === 'attention' ? 'bg-working-ink' : 'bg-accent',
                      )}
                    />
                  ) : null}
                </button>
              );
            })}
          </div>
          <span className="flex items-center gap-0.5">
            <button
              type="button"
              onClick={() => onOpenPalette?.()}
              aria-label="Search workspaces and commands"
              title={`Search (${paletteKeys()})`}
              data-sidebar-search
              className="flex h-5 w-5 items-center justify-center rounded text-muted transition-colors hover:text-fg hover:bg-fg/10 min-[900px]:h-6 min-[900px]:w-7 min-[900px]:rounded-md"
            >
              <Search size={13} />
            </button>
            {sidebarView === 'projects' ? (
              <button
                type="button"
                onClick={() => onNewWorkspace?.()}
                aria-label="New workspace"
                title="New workspace"
                className="flex h-5 w-5 items-center justify-center rounded text-muted transition-colors hover:text-fg hover:bg-fg/10 min-[900px]:h-6 min-[900px]:w-7 min-[900px]:rounded-md"
              >
                <Plus size={13} />
              </button>
            ) : null}
            {sidebarView === 'personal' && onCreatePersonalBot ? (
              <button
                type="button"
                onClick={onCreatePersonalBot}
                aria-label="New personal bot"
                title="New personal bot"
                className="flex h-5 w-5 items-center justify-center rounded text-muted transition-colors hover:text-fg hover:bg-fg/10 min-[900px]:h-6 min-[900px]:w-7 min-[900px]:rounded-md"
              >
                <Plus size={13} />
              </button>
            ) : null}
          </span>
        </div>
      </div>

      {combineJobs && combineJobs.length > 0 ? (
        <CombineJobsBanner
          jobs={combineJobs}
          onResume={onResumeCombine}
          onCancel={onCancelCombine}
        />
      ) : null}

      {sidebarView === 'projects' && selection.selected.size > 0 && actions ? (
        <div
          role="toolbar"
          aria-label="Selected sessions"
          className="flex shrink-0 items-center gap-1.5 border-b border-border bg-unread/10 px-2.5 py-1.5 text-[12px] text-fg"
        >
          <span className="min-w-0 flex-1 truncate">{selection.selected.size} selected</span>
          {selection.selected.size >= 2 && onCombineSessions ? (
            <button
              type="button"
              disabled={!combineEligibility?.ok}
              title={
                combineEligibility?.ok
                  ? `Combine ${selection.selected.size} sessions`
                  : combineEligibility?.reason
              }
              onClick={() => setOverlay({ kind: 'combine-sessions' })}
              className="flex items-center gap-1 rounded px-1.5 py-0.5 text-accent transition-colors hover:bg-accent/10 disabled:cursor-not-allowed disabled:opacity-45"
            >
              <Merge size={12} /> Combine
            </button>
          ) : null}
          <button
            type="button"
            onClick={() => setOverlay({ kind: 'bulk-delete' })}
            className="flex items-center gap-1 rounded px-1.5 py-0.5 text-danger hover:bg-danger/10"
          >
            <Trash2 size={12} /> Delete
          </button>
          <button
            type="button"
            aria-label="Clear selection"
            title="Clear selection"
            onClick={() => setSelection(EMPTY_SELECTION)}
            className="flex h-5 w-5 items-center justify-center rounded hover:bg-fg/10"
          >
            <X size={12} />
          </button>
        </div>
      ) : null}

      {/* Scrollable tree / flat bots list */}
      <nav
        aria-label={{ projects: 'Workspaces', bots: 'Bots', personal: 'Personal bots' }[sidebarView]}
        className="sidebar-scroll min-h-0 flex-1 overflow-y-auto px-2 pb-2 pt-1"
      >
        {botsView ? (
          <BotsSidebarView
            personal={sidebarView === 'personal'}
            onCreatePersonalBot={onCreatePersonalBot}
            projects={sidebarView === 'personal' ? ownedProjects : projects}
            botsByProject={botsByProject}
            hostSections={sidebarView === 'personal' ? undefined : hostSections}
            hostFilter={prefs.host_filter}
            botSessionsById={botSessionsById}
            runningManagedByBot={runningManagedByBot}
            managedSessionsByBot={managedSessionsByBot}
            compactingSessionIds={compactingSessionIds}
            activeSessionId={activeSessionId}
            showModels={prefs.show_models}
            botOrder={botOrder}
            onMoveBot={onMoveBot}
            onSelectBot={onSelectBot}
            onSelectManagedSession={
              onSelectManagedSession ??
              (onSelectSession
                ? (session) => onSelectSession(session.workspace_id ?? '', session.id)
                : undefined)
            }
            onCreateBot={onCreateBot}
            nowMs={nowMs}
          />
        ) : (
          <>
        {visibleHosts.length > 0 ? (
          <div
            aria-label="Connected hosts"
            className="mb-2 space-y-1 border-b border-border pb-2"
          >
            {visibleHosts.map((host) => {
              const formatted = formatHostLabel(host, hostNamesById.get(host.id));
              return (
                <div
                  key={host.id}
                  className="flex items-center gap-1.5 px-1.5 py-0.5 text-[11px] text-muted"
                >
                  <Server size={11} className="shrink-0 text-faint" />
                  <span className="min-w-0 truncate font-medium">{formatted.label}</span>
                  {formatted.detail ? (
                    <span className="min-w-0 truncate text-faint">
                      {formatted.detail}
                    </span>
                  ) : null}
                </div>
              );
            })}
          </div>
        ) : null}

        {hostSections ? (
          <div className="space-y-3" data-host-sections>
            {hostSections.map((host) => (
              <HostSectionView
                key={host.id}
                host={host}
                prefs={prefs}
                collapsed={collapsedSet}
                hostActions={hostActions}
                activeWorkspaceId={activeWorkspaceId}
                activeSessionId={activeSessionId}
                onToggleCollapsed={onToggleCollapsed}
                nowMs={nowMs}
                onSelectHostWorkspace={onSelectHostWorkspace}
                onSelectHostSession={onSelectHostSession}
                activeProps={
                  host.active
                    ? {
                        multiSelectedIds: selection.selected,
                        onSelectSession: onSessionClick,
                        onSelectWorkspace,
                        onOpenProjectMenu: actions
                          ? (project, at) => setOverlay({ kind: 'project-menu', project, at })
                          : undefined,
                        onOpenSessionMenu: actions ? openSessionMenu : undefined,
                        onOpenWorkspaceMenu: actions
                          ? (workspace, at) => setOverlay({ kind: 'workspace-menu', workspace, at })
                          : undefined,
                        onDropSession,
                        onNewWorkspace,
                        onOpenInSplit,
                        onReorderProjects: reorderProjects,
                        onMoveWorkspace: moveWorkspace,
                        botsByProject,
                        botOrder,
                        onMoveBot,
                        runningManagedByBot,
                        compactingSessionIds,
                        botSessionsById,
                        onSelectBot,
                        onCreateBot,
                        onNewSession,
                      }
                    : undefined
                }
              />
            ))}
          </div>
        ) : groups.length === 0 ? (
          <div className="px-2 py-8 text-center text-[12px] text-muted">
            No matching workspaces
          </div>
        ) : (
          <SidebarGroups
            groups={groups}
            collapsed={collapsedSet}
            nowMs={nowMs}
            showModels={prefs.show_models}
            activeWorkspaceId={activeWorkspaceId}
            activeSessionId={activeSessionId}
            multiSelectedIds={selection.selected}
            onToggleCollapsed={onToggleCollapsed}
            onSelectWorkspace={onSelectWorkspace}
            onSelectSession={onSessionClick}
            onOpenProjectMenu={actions ? (project, at) => setOverlay({ kind: 'project-menu', project, at }) : undefined}
            onOpenSessionMenu={actions ? openSessionMenu : undefined}
            onOpenWorkspaceMenu={actions ? (workspace, at) => setOverlay({ kind: 'workspace-menu', workspace, at }) : undefined}
            onDropSession={onDropSession}
            onNewWorkspace={onNewWorkspace}
            onOpenInSplit={onOpenInSplit}
            onReorderProjects={reorderProjects}
            onMoveWorkspace={moveWorkspace}
            botsByProject={botsByProject}
            botOrder={botOrder}
            onMoveBot={onMoveBot}
            runningManagedByBot={runningManagedByBot}
            compactingSessionIds={compactingSessionIds}
            botSessionsById={botSessionsById}
            onSelectBot={onSelectBot}
            onCreateBot={onCreateBot}
            onNewSession={onNewSession}
          />
        )}
          </>
        )}
      </nav>
      {actions ? (
        <SidebarOverlays
          overlay={overlay}
          workspaceMoves={(id) => {
            if (!moveWorkspace) return undefined;
            // Up and down stay within the pinned or unpinned block, past what is shown.
            const siblings = workspaceSiblings(groups);
            const list = siblings.find((ids) => ids.includes(id)) ?? [];
            const step = (delta: -1 | 1) => {
              const move = stepMove(list, id, delta);
              return move
                ? () => {
                    setOverlay(null);
                    moveWorkspace(move);
                  }
                : undefined;
            };
            return { onUp: step(-1), onDown: step(1) };
          }}
          actions={actions}
          workspaces={workspaces}
          selectedSessions={selectedSessions}
          allSessions={sessions}
          botSessionIds={botSessionIds}
          lockedSessionIds={lockedSessionIds}
          onCombineSessions={onCombineSessions}
          onOpen={setOverlay}
          onClose={() => {
            if (overlay?.kind === 'bulk-delete' || overlay?.kind === 'combine-sessions') {
              setSelection(EMPTY_SELECTION);
            }
            setOverlay(null);
          }}
        />
      ) : null}
    </div>
  );
}
