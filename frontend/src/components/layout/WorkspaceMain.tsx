import { Suspense, lazy, type ReactNode } from 'react';
import type { BotView } from '../../api/bots';
import type { CombineJobView } from '../../api/combine';
import type { BotOverviewActions } from '../session/overview/BotOverview';
import type { ApiClient } from '../../api/http';
import type { ModelInfo, ProjectRecord, SessionRecord } from '../../api/types';
import type { ConnectionState, MahcodeSocket } from '../../api/ws';
import type { AutomationRoute } from '../../lib/automations/route';
import type { AuthView } from '../../session/useAuthState';
import type { ServerConfig } from '../../store/servers';
import type { useAutomations } from '../automations/useAutomations';
import { AuthNotice } from '../servers/AuthNotice';
import { DraftSessionPane } from '../session/DraftSessionPane';
import { SessionPane } from '../session/SessionPane';
import type { SessionDraft } from '../../session/draftSession';
import type { WorkspaceCommandActions } from '../session/useSlashCommands';
import { Spinner } from '../ui/primitives';
import type { PinnedTabItem, TabKind } from '../../api/uiState';
import type { WorkspaceLayoutApi } from '../../workspace/useWorkspaceLayout';
import { hasTabShell, tabCount } from '../../workspace/layoutOps';
import { EmptyState } from './EmptyState';
import { WorkspaceTabs } from './WorkspaceTabs';

const AutomationsView = lazy(() => import('../automations/AutomationsView').then((m) => ({ default: m.AutomationsView })));
const MemoriesView = lazy(() => import('../memories/MemoriesView').then((m) => ({ default: m.MemoriesView })));

export interface PinnedTabsShell {
  items: readonly PinnedTabItem[];
  activeViewKind?: TabKind | null;
  tabSubtitles?: ReadonlyMap<string, string>;
  tabTooltips?: ReadonlyMap<string, string>;
  onActivate: (item: PinnedTabItem) => void;
  onUnpin: (id: string) => void;
  onPinSession: (sessionId: string, index?: number) => void;
  onPinView?: (kind: 'memories' | 'automations', index?: number) => void;
  onReorder: (id: string, targetIndex: number) => void;
}

export interface WorkspaceMainProps {
  api: ApiClient;
  socket: MahcodeSocket;
  server: ServerConfig;
  connection: ConnectionState;
  auth: AuthView;
  relayed: boolean;
  activeId: string | null;
  active: SessionRecord | null;
  autoRoute: AutomationRoute | null;
  /** Route shown inside an `automations` panel tab (defaults to `{ kind: 'list' }`). */
  automationTabRoute?: AutomationRoute;
  /** Non-tabbed / mobile fallback for the Memories view. */
  memoriesOpen?: boolean;
  automations: ReturnType<typeof useAutomations>;
  projects: ProjectRecord[];
  sessions: SessionRecord[];
  models: ModelInfo[];
  commands: WorkspaceCommandActions;
  select: (id: string | null) => void;
  openAutomations: (route: AutomationRoute) => void;
  onOpenMenu: () => void;
  onEditServer: () => void;
  onNewSession: () => void;
  /** Set while there are no bots: the empty pane offers to make one. */
  onCreateFirstBot?: () => void;
  /** Unsent new-session draft; takes over the main pane. */
  draft?: SessionDraft | null;
  draftLabel?: string | null;
  /** The `+` tab button: start a draft in the current workspace (optionally with a model). */
  onNewDraft: (model?: string | null) => void;
  /** Leave the unsent draft (its tab's ×). */
  onDiscardDraft?: () => void;
  onDraftCreated: (session: SessionRecord) => void;
  onSessionChanged: (session: SessionRecord) => void;
  onSessionDeleted: (id: string) => void;
  /** Synced tab/split layout of the active workspace; absent -> a single pane. */
  layout?: WorkspaceLayoutApi | null;
  desktop?: boolean;
  /** Window controls folded into the top tab strip on desktop (replaces the header row). */
  tabChrome?: { leading?: ReactNode; trailing?: ReactNode };
  /** Server-synced pinned tabs and preview-slot callbacks. */
  pinnedTabsShell?: PinnedTabsShell;
  /** Project and checkout folder of the workspace whose tabs are shown (terminal tabs open there). */
  layoutWorkspace?: { projectId: string; path: string } | null;
  /** Project Bot lookup & overview actions. */
  botBySessionId?: (sessionId: string | null | undefined) => BotView | undefined;
  botActions?: BotOverviewActions;
  combineJobBySessionId?: (sessionId: string | null | undefined) => CombineJobView | undefined;
  onResumeCombine?: (jobId: string) => void;
  onCancelCombine?: (jobId: string) => void;
}

/** The main pane: automations, the workspace's tab/split layout, one `SessionPane` (fallback), or the empty state. */
export function WorkspaceMain(p: WorkspaceMainProps) {
  const { active, activeId } = p;
  if (p.autoRoute) {
    return (
      <Suspense
        fallback={
          <div className="flex flex-1 items-center justify-center text-muted">
            <Spinner className="h-5 w-5" />
          </div>
        }
      >
        <AutomationsView
          api={p.api}
          socket={p.socket}
          route={p.autoRoute}
          model={p.automations}
          projects={p.projects}
          models={p.models}
          navigate={p.openAutomations}
          onOpenSession={p.select}
          onOpenMenu={p.onOpenMenu}
        />
      </Suspense>
    );
  }
  if (p.memoriesOpen) {
    return (
      <Suspense
        fallback={
          <div className="flex flex-1 items-center justify-center text-muted">
            <Spinner className="h-5 w-5" />
          </div>
        }
      >
        <MemoriesView
          api={p.api}
          socket={p.socket}
          models={p.models}
          projects={p.projects}
          onOpenMenu={p.onOpenMenu}
        />
      </Suspense>
    );
  }
  const desktopMode = p.desktop ?? true;
  const pinnedCount = p.pinnedTabsShell?.items.length ?? 0;
  const tabbed =
    p.layout &&
    (desktopMode
      ? hasTabShell(p.layout.layout, pinnedCount)
      : tabCount(p.layout.layout) > 0);
  // Desktop keeps the tab strip and shows the draft as a transient tab inside it.
  if (tabbed && p.layout && desktopMode) return <WorkspaceTabs main={p} shell={p.layout} desktop />;
  if (p.draft) return renderDraftPane(p, false);
  if (tabbed && p.layout) return <WorkspaceTabs main={p} shell={p.layout} desktop={false} />;
  if (!activeId) {
    return (
      <EmptyState
        notice={<AuthNotice state={p.auth.state} now={p.auth.now} relay={p.relayed} onEditServer={p.onEditServer} />}
        onMenu={p.onOpenMenu}
        onNew={p.onNewSession}
        onCreateBot={p.onCreateFirstBot}
      />
    );
  }
  const owner = active?.owner_session_id ? p.sessions.find((s) => s.id === active.owner_session_id) : null;
  const ownerBot = owner ? p.botBySessionId?.(owner.id) ?? null : null;
  return (
    <SessionPane
      key={activeId}
      api={p.api}
      socket={p.socket}
      server={p.server}
      sessionId={activeId}
      record={active}
      models={p.models}
      connection={p.connection}
      auth={p.auth}
      onEditServer={p.onEditServer}
      onOpenMenu={p.onOpenMenu}
      onSessionChanged={p.onSessionChanged}
      onSelectSession={p.select}
      projectPath={p.projects.find((x) => x.id === active?.project_id)?.path ?? null}
      commands={p.commands}
      automation={
        // A removed schedule has no page left to link to.
        active?.automation_id && p.automations.names.has(active.automation_id)
          ? {
              name: p.automations.names.get(active.automation_id)!,
              onOpen: () => p.openAutomations({ kind: 'detail', id: active.automation_id! }),
            }
          : null
      }
      attachedSessions={p.sessions}
      ownerSession={
        owner
          ? {
              title: ownerBot?.name?.trim() || owner.title?.trim() || owner.agent || 'owner session',
              botIcon: ownerBot?.icon ?? null,
              isBot: Boolean(ownerBot),
              onOpen: () => p.select(owner.id),
            }
          : null
      }
      onDeleted={p.onSessionDeleted}
      bot={p.botBySessionId?.(activeId) ?? null}
      botActions={p.botActions}
      combineJob={p.combineJobBySessionId?.(activeId) ?? null}
      onResumeCombine={p.onResumeCombine}
      onCancelCombine={p.onCancelCombine}
    />
  );
}

/** The unsent new-session pane; `hideHeader` inside the desktop tab layout. */
export function renderDraftPane(p: WorkspaceMainProps, hideHeader: boolean) {
  const draft = p.draft!;
  const project = p.projects.find((x) => x.id === draft.projectId);
  return (
    <DraftSessionPane
      key={`${draft.workspaceId}:${draft.projectId}:${draft.model ?? ''}`}
      api={p.api}
      socket={p.socket}
      server={p.server}
      draft={draft}
      label={p.draftLabel ?? null}
      projectPath={project?.path ?? null}
      models={p.models}
      connection={p.connection}
      onOpenMenu={p.onOpenMenu}
      onCreated={p.onDraftCreated}
      hideHeader={hideHeader}
    />
  );
}
