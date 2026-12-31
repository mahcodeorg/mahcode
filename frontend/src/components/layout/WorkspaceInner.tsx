import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { ApiError } from '../../api/errors';
import type { ApiClient } from '../../api/http';
import type { SessionRecord } from '../../api/types';
import { markSessionRead } from '../../api/workspacesHttp';
import type { ConnectionState, MahcodeSocket } from '../../api/ws';
import { useAuthState } from '../../session/useAuthState';
import { useWorkspaceData } from '../../session/useWorkspaceData';
import type { ServerConfig, ServerDraft } from '../../store/servers';
import { DESKTOP_QUERY, useMediaQuery } from '../../workspace/useMediaQuery';
import { useSessionRoute } from '../../workspace/useSessionRoute';
import { withSessionUnread } from '../../workspace/readState';
import { useShellActions } from '../../workspace/useShellActions';
import { useSidebarActions } from '../../workspace/useSidebarActions';
import { useShellShortcuts } from '../../workspace/useShellShortcuts';
import { useHostShell } from '../../workspace/useHostShell';
import { useActiveWorkspaceSync } from '../../workspace/useActiveWorkspaceSync';
import { useShellOverlays } from '../../workspace/useShellOverlays';
import { useShellPanels } from '../../workspace/useShellPanels';
import { parseSettingsHash, type SettingsSectionId } from '../settings/settingsNav';
import { useOpenSettingsRequests } from '../../lib/openSettings';
import { useUiStateSync } from '../../workspace/useUiStateSync';
import { useWorkspaceTree } from '../../workspace/useWorkspaceTree';
import { useSessionDraft } from '../../workspace/useSessionDraft';
import { draftLabel } from '../../session/draftSession';
import { useLayoutShell } from '../../workspace/useLayoutShell';
import { resolveLayoutWorkspaceId } from '../../workspace/layoutAnchor';
import { focusedTabKind, hasTabShell, sessionRefs } from '../../workspace/layoutOps';
import type { AutomationRoute } from '../../lib/automations/route';
import type { BotView, CreateBotRequest } from '../../api/bots';
import { useBots } from '../../hooks/useBots';
import { useBotOrder } from '../../workspace/useBotOrder';
import { useCombineJobs } from '../../hooks/useCombineJobs';
import { BotPreferencesProvider } from '../bots/BotPreferences';
import { CreateBotDialog } from '../bots/CreateBotDialog';
import type { BotOverviewActions } from '../session/overview/BotOverview';
import { usePersonalProjects } from '../bots/usePersonalProjects';
import { sortManagedSessions } from '../session/overview/ManagedSessionsModal';
import { useAutomations } from '../automations/useAutomations';
import { toast, Toaster } from '../ui/Toast';
import { useSidebarWidth } from './SidebarResizer';
import { OnboardingFlow } from '../onboarding/OnboardingFlow';
import { useOnboarding } from '../onboarding/useOnboarding';
import { focusComposer } from '../onboarding/focusComposer';
import { useServerTabs } from './useServerTabs';
import { useShellPalette } from './useShellPalette';
import { useStatusBarData } from './useStatusBarData';
import { useWorkspaceCommands } from './useWorkspaceCommands';
import { WorkspaceDialogs } from './WorkspaceDialogs';
import { WorkspaceMain, type PinnedTabsShell } from './WorkspaceMain';
import { WorkspaceRightPanel } from './WorkspaceRightPanel';
import { WorkspaceSidebarPane } from './WorkspaceSidebarPane';
import { LeftNavRail } from './LeftNavRail';
import { SidebarToggleButton, TrailingWindowControls } from '../shell/WindowControls';
import { prefetchLayouts } from '../../workspace/layoutCache';
import {
  createSessionPinnedTab,
  createViewPinnedTab,
  pinTab,
  removePinnedSession,
  reorderPinnedTab,
  unpinTab,
} from '../../tabs/pinnedTabs';
import { WorkspaceView } from './WorkspaceView';
import { useOverlayEntry } from '../ui/useOverlayEntry';
import { useWorkspacePush } from '../../push/useWorkspacePush';
import { PromptSeenContext } from '../../session/promptSeen';

export interface WorkspaceProps {
  server: ServerConfig;
  version: string;
  onSwitchServer: () => void;
  /** Save edits to this server (e.g. a replacement token); reconnects with them. */
  onUpdateServer: (draft: ServerDraft) => void;
  /** Open the relay pairing screen (a relay server whose access was revoked). */
  onPair?: () => void;
  /** All configured servers, in list order (desktop server tabs). */
  servers?: ServerConfig[];
  /** Switch to another configured server immediately. */
  onSelectServer?: (id: string) => void;
  /** Add a server from the tab strip's menu (and switch to it). */
  onAddServer?: (draft: ServerDraft) => void;
  /** Remove a configured server (host header menu). */
  onRemoveServer?: (id: string) => void;
}

const toastError = (message: string) => toast(message, 'error', 6000);

export function WorkspaceInner({
  api,
  socket,
  server,
  version,
  onSwitchServer,
  onUpdateServer,
  onPair,
  servers = [server],
  onSelectServer,
  onAddServer,
  onRemoveServer,
}: WorkspaceProps & { api: ApiClient; socket: MahcodeSocket }) {
  const data = useWorkspaceData(api, socket, server.id);
  const bots = useBots(api, socket);
  const automations = useAutomations(api, socket);
  const desktop = useMediaQuery(DESKTOP_QUERY);
  const sidebarWidth = useSidebarWidth();
  const ui = useUiStateSync(api, socket);
  const botOrder = useBotOrder(ui, toastError);
  const personal = usePersonalProjects(bots.bots, data.projects);
  const tree = useWorkspaceTree(api, socket, personal.allProjects, data.patchSession);
  // Lists and pickers leave out the folders of personal bots.
  const listedWorkspaces = useMemo(
    () => tree.workspaces.filter((w) => !personal.ids.has(w.project_id)),
    [tree.workspaces, personal.ids],
  );
  const { drawerOpen, setDrawerOpen, closeDrawer, paletteOpen, setPaletteOpen, creating, setCreating } = useShellOverlays();
  useOverlayEntry(!desktop && drawerOpen, closeDrawer);
  const [pageVisible, setPageVisible] = useState(
    () => typeof document === 'undefined' || document.visibilityState !== 'hidden',
  );
  useEffect(() => {
    const onVisibility = () => setPageVisible(document.visibilityState !== 'hidden');
    document.addEventListener('visibilitychange', onVisibility);
    return () => document.removeEventListener('visibilitychange', onVisibility);
  }, []);
  const viewing = pageVisible && (desktop || !drawerOpen);
  const [connection, setConnection] = useState<ConnectionState>(socket.connectionState);
  const auth = useAuthState(server.id);
  const [editingServer, setEditingServer] = useState(false);
  const [addingServer, setAddingServer] = useState(false);
  const [settingsOpen, setSettingsOpen] = useState(() => parseSettingsHash(window.location.hash) !== null);
  const [settingsInitialSection, setSettingsInitialSection] = useState<SettingsSectionId | undefined>(undefined);
  const [memoriesOpen, setMemoriesOpen] = useState(false);
  const [automationTabRoute, setAutomationTabRoute] = useState<AutomationRoute>({ kind: 'list' });
  const relayed = server.kind === 'relay';
  const revoked = relayed && auth.state.kind === 'token_rejected';
  // Relay servers have no token form: a revoked device pairs again, otherwise
  // "edit" shows the machine's paired devices.
  const editServer = useCallback(() => {
    setDrawerOpen(false);
    if (revoked && onPair) onPair();
    else setEditingServer(true);
  }, [revoked, onPair]);

  useEffect(() => socket.onState((state) => setConnection(state)), [socket]);
  const selectServer = useCallback((id: string) => onSelectServer?.(id), [onSelectServer]);
  const serverTabs = useServerTabs({ servers, activeId: server.id, connection, onSelect: selectServer });

  const loadedIds = useMemo(
    () => (data.loading || data.error ? null : data.sessions.map((s) => s.id)),
    [data.loading, data.error, data.sessions],
  );
  const { activeId, autoRoute, select: routeSelect, openAutomations } = useSessionRoute(server.id, socket, loadedIds, closeDrawer);
  const active = data.sessions.find((s) => s.id === activeId) ?? null;
  const activeWorkspaceId = active?.workspace_id ?? ui.activeWorkspaceId;
  const activeWorkspace = tree.workspaces.find((w) => w.id === activeWorkspaceId) ?? null;
  // The review panel is all git, so a personal bot's folder has none.
  const reviewWorkspaceId = activeWorkspace && personal.ids.has(activeWorkspace.project_id) ? null : activeWorkspaceId;

  // The layout stays anchored to the active workspace while a foreign session
  // (a worker split next to its coordinator) is focused as a tab inside it.
  const layoutTabs = useRef<{ workspaceId: string | null; ids: string[] }>({ workspaceId: null, ids: [] });
  const anchor = ui.activeWorkspaceId;
  const layoutWorkspaceId = resolveLayoutWorkspaceId(
    anchor,
    active,
    layoutTabs.current.workspaceId === anchor ? layoutTabs.current.ids : [],
  );

  const pinnedSessionIds = useMemo(
    () => new Set(ui.pinnedTabs.filter((t) => t.kind === 'session').map((t) => t.ref)),
    [ui.pinnedTabs],
  );

  const layoutShell = useLayoutShell({
    api,
    socket,
    desktop,
    workspaceId: layoutWorkspaceId,
    activeId,
    sessions: data.sessions,
    sessionsLoaded: loadedIds !== null,
    select: routeSelect,
    suspended: autoRoute !== null,
    pinnedSessionIds,
  });

  // Desktop: load every workspace's tab layout up front so switching never
  // shows the untabbed view (and its header) while one loads.
  const workspaceIdsKey = tree.workspaces.map((w) => w.id).join(',');
  useEffect(() => {
    if (desktop && workspaceIdsKey) prefetchLayouts(api.workspaceClient(), workspaceIdsKey.split(','));
  }, [api, desktop, workspaceIdsKey]);

  layoutTabs.current = {
    workspaceId: layoutWorkspaceId,
    ids: layoutShell?.layout ? sessionRefs(layoutShell.layout) : [],
  };

  const setActiveWorkspace = useActiveWorkspaceSync(ui, layoutWorkspaceId);
  const layoutWorkspace = tree.workspaces.find((w) => w.id === layoutWorkspaceId) ?? null;

  // "New session" opens an unsent draft; the session is created on its first message.
  const draftNav = useMemo(
    () => ({
      activeId,
      focused: layoutShell?.focusedSessionId ?? null,
      layoutWorkspaceId,
      autoRoute: autoRoute !== null,
    }),
    [activeId, layoutShell?.focusedSessionId, layoutWorkspaceId, autoRoute],
  );
  const draft = useSessionDraft({ workspaces: tree.workspaces, setActiveWorkspace, nav: draftNav });
  const { discard: discardDraft } = draft;
  // Explicit navigation leaves the draft even when it re-selects the current session.
  const select = useCallback(
    (id: string | null) => {
      discardDraft();
      setMemoriesOpen(false);
      routeSelect(id);
    },
    [discardDraft, routeSelect],
  );

  const activeBot = activeId ? bots.botBySessionId(activeId) : undefined;
  const actions = useShellActions({
    api,
    socket,
    sessions: data.sessions,
    active,
    upsertSession: data.upsertSession,
    patchSession: data.patchSession,
    upsertWorkspace: tree.upsert,
    select,
    setActiveWorkspace,
    openDraftInWorkspace: draft.openInWorkspace,
    viewing,
    activeBotCompacted: activeBot?.compacted_since_read === true,
    onClearBotCompacted: bots.clearCompactedHint,
  });

  const combine = useCombineJobs(api, socket, {
    onRefreshSessions: data.refresh,
    onOpenSession: (sessionId) => {
      const target = data.sessions.find((s) => s.id === sessionId);
      actions.openSession(sessionId, target?.workspace_id ?? null);
    },
  });

  const sidebarActions = useSidebarActions({
    api,
    baseUrl: server.baseUrl,
    data,
    tree,
    activeId,
    select,
    openWorkspace: actions.openWorkspace,
    newSessionIn: actions.newSessionIn,
    moveSession: actions.moveSession,
  });

  const slash = useWorkspaceCommands({
    api,
    baseModels: data.models,
    active,
    upsertSession: data.upsertSession,
    select,
    openDraft: draft.openBeside,
    revealSidebar: () => (desktop ? ui.update({ prefs: { panels: { sidebar_open: true } } }) : setDrawerOpen(true)),
    exit: onSwitchServer,
  });

  const { panels, toggleSidebar, toggleRightPanel } = useShellPanels(ui, desktop, setDrawerOpen);
  useShellShortcuts({
    palette: () => setPaletteOpen((o) => !o),
    'new-workspace': () => actions.openNewWorkspace(active?.project_id),
    'toggle-sidebar': toggleSidebar,
    'toggle-right-panel': desktop ? toggleRightPanel : undefined,
  });

  // `openSettings` takes a required section so it can't be wired to a click, which would pass the event.
  const openSettings = useCallback((section: SettingsSectionId) => {
    setDrawerOpen(false);
    setSettingsInitialSection(section);
    setSettingsOpen(true);
  }, []);
  useOpenSettingsRequests(openSettings);
  const showSettings = useCallback(() => {
    setDrawerOpen(false);
    setSettingsInitialSection(undefined);
    setSettingsOpen(true);
  }, [setDrawerOpen]);

  const leaveSettings = useCallback(() => {
    setSettingsOpen(false);
    setSettingsInitialSection(undefined);
    setDrawerOpen(false);
    // Also drops a `#/settings` address, so a reload doesn't reopen it.
    if (parseSettingsHash(window.location.hash) !== null) window.history.replaceState(null, '', '#/');
  }, [setDrawerOpen]);
  const setup = useOnboarding(api, leaveSettings);
  const openBotChat = useCallback(
    async (created: BotView) => {
      setup.close();
      // The session has to be listed before it can be opened.
      const session = await api.getSession(created.session_id).catch(() => null);
      if (session) data.upsertSession(session);
      actions.openSession(created.session_id, session?.workspace_id ?? null);
      focusComposer();
      void data.refresh();
    },
    [api, setup, data, actions],
  );

  const [createBotProjectId, setCreateBotProjectId] = useState<string | null>(null);
  const [creatingPersonalBot, setCreatingPersonalBot] = useState(false);
  const [forkingBot, setForkingBot] = useState<BotView | null>(null);
  const [creatingBot, setCreatingBot] = useState(false);
  const [createBotError, setCreateBotError] = useState<string | null>(null);

  const treeSessions = useMemo(
    () =>
      data.sessions.filter(
        (s) =>
          !s.parent_session_id &&
          !personal.ids.has(s.project_id) &&
          !(s.hidden === true || (Boolean(s.owner_session_id) && s.hidden !== false)) &&
          !bots.botSessionIds.has(s.id),
      ),
    [data.sessions, bots.botSessionIds, personal.ids],
  );

  // Bot sessions are filtered out of the tree, but their rows show their activity.
  const botSessionsById = useMemo(
    () => new Map(data.sessions.filter((s) => bots.botSessionIds.has(s.id)).map((s) => [s.id, s])),
    [data.sessions, bots.botSessionIds],
  );

  const botsByProject = useMemo(
    () => withSessionUnread(bots.botsByProject, botSessionsById),
    [bots.botsByProject, botSessionsById],
  );

  const runningManagedByBot = useMemo(() => {
    const map = new Map<string, number>();
    for (const s of data.sessions) {
      if (s.archived_at || s.status !== 'running' || !s.owner_session_id) continue;
      if (!bots.botSessionIds.has(s.owner_session_id)) continue;
      map.set(s.owner_session_id, (map.get(s.owner_session_id) ?? 0) + 1);
    }
    return map;
  }, [data.sessions, bots.botSessionIds]);

  const managedSessionsByBot = useMemo(() => {
    const grouped = new Map<string, SessionRecord[]>();
    for (const s of data.sessions) {
      if (s.archived_at || !s.owner_session_id) continue;
      if (!bots.botSessionIds.has(s.owner_session_id)) continue;
      const list = grouped.get(s.owner_session_id);
      if (list) list.push(s);
      else grouped.set(s.owner_session_id, [s]);
    }
    const sorted = new Map<string, readonly SessionRecord[]>();
    for (const [botSessionId, list] of grouped.entries()) {
      sorted.set(botSessionId, sortManagedSessions(list));
    }
    return sorted;
  }, [data.sessions, bots.botSessionIds]);

  const handleSelectBot = useCallback(
    (bot: BotView) => {
      const botSession = data.sessions.find((s) => s.id === bot.session_id);
      if (bot.unread) {
        if (botSession && !botSession.unread) {
          data.patchSession(bot.session_id, { unread: true });
        } else if (!botSession) {
          void markSessionRead(api.workspaceClient(), bot.session_id).catch(() => undefined);
        }
      }
      actions.openSession(bot.session_id, botSession?.workspace_id ?? null);
    },
    [api, data, actions],
  );

  const handleForkBot = useCallback((bot: BotView) => {
    setCreateBotError(null);
    setCreateBotProjectId(null);
    setCreatingPersonalBot(false);
    setForkingBot(bot);
  }, []);

  const handleCreateBotSubmit = useCallback(
    async (req: CreateBotRequest) => {
      if (!createBotProjectId && !creatingPersonalBot && !forkingBot) return;
      setCreatingBot(true);
      setCreateBotError(null);
      try {
        const created = forkingBot
          ? await bots.forkBot(forkingBot.id, req)
          : createBotProjectId
            ? await bots.createBot(createBotProjectId, req)
            : await bots.createPersonalBot(req);
        setCreateBotProjectId(null);
        setCreatingPersonalBot(false);
        setForkingBot(null);
        await data.refresh();
        actions.openSession(created.session_id, null);
      } catch (err) {
        setCreateBotError(
          (err as Error).message || (forkingBot ? 'Could not fork bot' : 'Could not create bot'),
        );
      } finally {
        setCreatingBot(false);
      }
    },
    [createBotProjectId, creatingPersonalBot, forkingBot, bots, data, actions],
  );

  const botActions = useMemo<BotOverviewActions>(
    () => ({
      onUpdateBot: bots.updateBot,
      onCompactBot: bots.compactBot,
      onDeleteBot: async (botId: string, deleteFolder?: boolean) => {
        const target = bots.bots.find((b) => b.id === botId);
        await bots.deleteBot(botId, deleteFolder);
        if (target) {
          layoutShell?.closeSession(target.session_id);
          data.removeSession(target.session_id);
          if (activeId === target.session_id) select(null);
        }
      },
      onStopSession: async (sessionId: string) => {
        await api.cancelSession(sessionId);
      },
      onOpenSession: (sessionId: string) => {
        const target = data.sessions.find((s) => s.id === sessionId);
        actions.openSession(sessionId, target?.workspace_id ?? null);
      },
    }),
    [bots, api, data, actions, layoutShell, activeId, select],
  );
  const hostShell = useHostShell({
    servers,
    server,
    api,
    desktop,
    connection,
    probes: serverTabs.probes,
    projects: data.projects,
    workspaces: listedWorkspaces,
    sessions: data.sessions,
    selectServer,
    selectActive: (workspaceId, sessionId) => actions.openSession(sessionId, workspaceId),
    openActiveWorkspace: actions.openWorkspace,
    editActive: editServer,
    reconnectActive: () => {
      socket.reconnectNow();
      data.refresh();
      tree.refresh();
    },
    removeServer: onRemoveServer,
  });
  const paletteItems = useShellPalette({
    projects: data.projects,
    workspaces: listedWorkspaces,
    sessions: data.sessions,
    hostShell,
    desktop,
    activeWorkspaceId,
    layoutShell,
    actions,
    switchHost: selectServer,
    toggleSidebar,
    toggleRightPanel,
    openSettings: showSettings,
  });
  const statusExtras = useStatusBarData({
    api,
    socket,
    sessions: data.sessions,
    reachable: hostShell.summary.reachable,
    total: hostShell.summary.total,
    ui,
    onOpenQuotaSettings: useCallback(() => openSettings('quota'), [openSettings]),
  });
  // A tapped notification: drop whatever is in front and show the session. One
  // created while the app was away is fetched first; an unknown one is ignored.
  const showPushed = (target: SessionRecord) => {
    setup.close();
    leaveSettings();
    setPaletteOpen(false);
    setCreating(null);
    setEditingServer(false);
    setAddingServer(false);
    setCreateBotProjectId(null);
    setCreatingPersonalBot(false);
    setForkingBot(null);
    actions.closeNewWorkspace();
    actions.openSession(target.id, target.workspace_id ?? null);
  };
  const latestShowPushed = useRef(showPushed);
  latestShowPushed.current = showPushed;
  const openFromPush = async (sessionId: string, alive: () => boolean) => {
    let target = data.sessions.find((s) => s.id === sessionId);
    if (!target) {
      try {
        target = await api.getSession(sessionId);
      } catch (error) {
        return error instanceof ApiError && error.status === 404;
      }
      if (!alive()) return false;
      data.upsertSession(target);
    }
    latestShowPushed.current(target);
    return true;
  };
  const activeTabKind = desktop ? focusedTabKind(layoutShell?.layout ?? null) : null;
  const automationsTabActive = desktop && activeTabKind === 'automations';
  const memoriesTabActive = desktop && activeTabKind === 'memories';
  const automationsActive = autoRoute !== null || automationsTabActive;
  const memoriesActive = memoriesOpen || memoriesTabActive;
  const onScreenId = viewing && !settingsOpen && !memoriesActive && !automationsActive ? activeId : null;
  useWorkspacePush(server.id, onScreenId, connection === 'open', openFromPush);
  const { seePrompt } = actions;
  const promptSeen = useCallback(
    (sessionId: string, requestId: string) => {
      if (sessionId === onScreenId) seePrompt(sessionId, requestId);
    },
    [onScreenId, seePrompt],
  );

  const handleOpenAutomations = useCallback(
    (route: AutomationRoute = { kind: 'list' }) => {
      setDrawerOpen(false);
      discardDraft();
      setMemoriesOpen(false);
      setAutomationTabRoute(route);
      if (desktop && layoutShell?.ready && layoutShell.openViewTab) {
        layoutShell.openViewTab('automations', { title: 'Automations' });
        return;
      }
      openAutomations(route);
    },
    [setDrawerOpen, discardDraft, desktop, layoutShell, openAutomations],
  );

  const handleOpenMemories = useCallback(() => {
    setDrawerOpen(false);
    discardDraft();
    if (desktop && layoutShell?.ready && layoutShell.openViewTab) {
      if (autoRoute) routeSelect(null);
      setMemoriesOpen(false);
      layoutShell.openViewTab('memories', { title: 'Memories' });
      return;
    }
    if (autoRoute) routeSelect(null);
    setMemoriesOpen(true);
  }, [setDrawerOpen, discardDraft, desktop, layoutShell, autoRoute, routeSelect]);

  const sidebar = (
    <WorkspaceSidebarPane
      hostShell={hostShell}
      desktop={desktop}
      onOpenInSplit={(id) => (desktop ? layoutShell?.openSession(id, { split: true }) : select(id))}
      serverTabs={serverTabs}
      switchable={onSelectServer !== undefined}
      ui={ui}
      projects={data.projects}
      workspaces={listedWorkspaces}
      sessions={treeSessions}
      models={data.models}
      activeWorkspaceId={activeWorkspaceId}
      activeSessionId={activeId}
      automationsActive={automationsActive}
      memoriesActive={memoriesActive}
      error={data.error ?? tree.error}
      sidebarActions={sidebarActions}
      actions={actions}
      selectServer={selectServer}
      onAddServer={() => setAddingServer(true)}
      onPair={onPair ?? onSwitchServer}
      onManage={onSwitchServer}
      onOpenPalette={() => {
        setDrawerOpen(false);
        setPaletteOpen(true);
      }}
      onRefresh={() => {
        data.refresh();
        tree.refresh();
      }}
      onAutomations={desktop ? undefined : () => handleOpenAutomations({ kind: 'list' })}
      onMemories={desktop ? undefined : handleOpenMemories}
      onAddProject={() => {
        setDrawerOpen(false);
        setCreating('project');
      }}
      onOpenSettings={desktop ? undefined : showSettings}
      botsByProject={botsByProject}
      runningManagedByBot={runningManagedByBot}
      botOrder={botOrder.order}
      onMoveBot={botOrder.moveBot}
      managedSessionsByBot={managedSessionsByBot}
      compactingSessionIds={bots.compactingSessionIds}
      botSessionIds={bots.botSessionIds}
      botSessionsById={botSessionsById}
      combineJobs={combine.jobs}
      lockedSessionIds={combine.lockedSessionIds}
      onCombineSessions={combine.startCombine}
      onResumeCombine={(jobId) => {
        void combine.resumeJob(jobId).catch(() => undefined);
      }}
      onCancelCombine={(jobId) => {
        void combine.cancelJob(jobId).catch(() => undefined);
      }}
      onSelectBot={handleSelectBot}
      onCreateBot={(projectId) => {
        setCreateBotError(null);
        setCreateBotProjectId(projectId);
      }}
      onCreatePersonalBot={() => {
        setCreateBotError(null);
        setDrawerOpen(false);
        setCreatingPersonalBot(true);
      }}
      onNewSession={(projectId) => {
        setDrawerOpen(false);
        draft.openInProject(projectId);
      }}
    />
  );

  const onSessionPicked = (projectId: string) => {
    setCreating(null);
    draft.openInProject(projectId);
  };
  const onDraftCreated = (session: SessionRecord) => {
    data.upsertSession(session);
    if (session.workspace_id) setActiveWorkspace(session.workspace_id);
    select(session.id);
  };
  const title = automationsActive
    ? 'Automations'
    : memoriesActive
      ? 'Memories'
      : draft.draft
        ? 'New session'
        : active
          ? active.title?.trim() || 'Untitled session'
          : server.name;
  const branch = activeWorkspace?.git?.branch;
  const subtitle =
    activeWorkspace && !personal.ids.has(activeWorkspace.project_id) && !automationsActive && !memoriesActive
      ? [activeWorkspace.display_name || activeWorkspace.name, branch].filter(Boolean).join(' · ')
      : undefined;

  const tabContext = useMemo(() => {
    const projectNames = new Map(personal.allProjects.map((proj) => [proj.id, proj.name] as const));
    const wsNames = new Map(
      tree.workspaces.map((ws) => [ws.id, ws.display_name || ws.name] as const),
    );
    const subtitles = new Map<string, string>();
    const tooltips = new Map<string, string>();
    for (const s of data.sessions) {
      const label = s.title?.trim() || s.agent || 'Untitled session';
      const projName = s.project_id ? projectNames.get(s.project_id) : undefined;
      const wsName = s.workspace_id ? wsNames.get(s.workspace_id) : undefined;
      // A personal bot's project is named after the bot: no second label.
      if (projName && !personal.ids.has(s.project_id)) subtitles.set(s.id, projName);
      const loc = [projName, wsName].filter(Boolean).join(' / ');
      tooltips.set(s.id, loc ? `${label} · ${loc}` : label);
    }
    return { subtitles, tooltips };
  }, [personal, data.sessions, tree.workspaces]);

  const pinnedTabsShell = useMemo<PinnedTabsShell>(
    () => ({
      items: ui.pinnedTabs,
      activeViewKind: automationsTabActive
        ? 'automations'
        : memoriesTabActive
          ? 'memories'
          : autoRoute
            ? 'automations'
            : null,
      tabSubtitles: tabContext.subtitles,
      tabTooltips: tabContext.tooltips,
      onActivate: (item) => {
        if (item.kind === 'session') {
          setMemoriesOpen(false);
          const live = data.sessions.find((s) => s.id === item.ref);
          const targetWs = live?.workspace_id ?? item.workspace_id ?? null;
          actions.openSession(item.ref, targetWs);
          if (targetWs === layoutWorkspaceId && layoutShell?.ready) {
            layoutShell.openSession(item.ref);
          }
        } else if (item.kind === 'automations') {
          handleOpenAutomations({ kind: 'list' });
        } else if (item.kind === 'memories') {
          handleOpenMemories();
        }
      },
      onUnpin: (id) => {
        const next = unpinTab(ui.pinnedTabs, id);
        if (next !== ui.pinnedTabs) ui.update({ pinned_tabs: next });
      },
      onPinSession: (sessionId, index) => {
        const session = data.sessions.find((s) => s.id === sessionId);
        if (!session) return;
        const next = pinTab(ui.pinnedTabs, createSessionPinnedTab(session), index);
        if (next !== ui.pinnedTabs) ui.update({ pinned_tabs: next });
      },
      onPinView: (kind, index) => {
        const label = kind === 'memories' ? 'Memories' : 'Automations';
        const next = pinTab(ui.pinnedTabs, createViewPinnedTab(kind, kind, label), index);
        if (next !== ui.pinnedTabs) ui.update({ pinned_tabs: next });
      },
      onReorder: (id, targetIndex) => {
        const next = reorderPinnedTab(ui.pinnedTabs, id, targetIndex);
        if (next !== ui.pinnedTabs) ui.update({ pinned_tabs: next });
      },
    }),
    [
      ui,
      autoRoute,
      automationsTabActive,
      memoriesTabActive,
      tabContext,
      data.sessions,
      actions,
      layoutWorkspaceId,
      layoutShell,
      handleOpenAutomations,
      handleOpenMemories,
    ],
  );

  // Same condition WorkspaceMain uses to keep the tab layout (a draft shows as a tab in it).
  const headerInTabs =
    desktop && !autoRoute && !memoriesOpen && hasTabShell(layoutShell?.layout ?? null, ui.pinnedTabs.length);

  return (
    <PromptSeenContext.Provider value={promptSeen}>
    <BotPreferencesProvider
      bots={bots.bots}
      api={api}
      socket={socket}
      models={slash.models}
      actions={botActions}
      onForkBot={handleForkBot}
    >
      {setup.open ? (
        <OnboardingFlow
          api={api}
          serverId={server.id}
          createBot={bots.createBot}
          createPersonalBot={bots.createPersonalBot}
          onCreated={(bot) => void openBotChat(bot)}
          onSkip={setup.close}
        />
      ) : (
      <WorkspaceView
        desktop={desktop}
        sidebarOpen={panels.sidebar_open}
        sidebarWidth={sidebarWidth.width}
        onResizeSidebar={sidebarWidth.setWidth}
        drawerOpen={drawerOpen}
        onOpenDrawer={() => setDrawerOpen(true)}
        onCloseDrawer={closeDrawer}
        rightPanelOpen={panels.right_panel_open}
        rightPanelWidth={panels.right_panel_width}
        statusBarVisible={panels.status_bar_visible}
        title={title}
        subtitle={subtitle}
        connection={connection}
        serverName={hostShell.summary.activeLabel || server.name}
        statusExtras={statusExtras}
        version={version}
        sessions={data.sessions}
        activeWorkspace={activeWorkspace}
        rail={
          desktop ? (
            <LeftNavRail
              automationsActive={automationsActive}
              memoriesActive={memoriesActive}
              settingsActive={settingsOpen}
              onOpenAutomations={() => handleOpenAutomations({ kind: 'list' })}
              onOpenMemories={handleOpenMemories}
              onOpenSettings={showSettings}
            />
          ) : undefined
        }
        sidebar={sidebar}
        onToggleSidebar={toggleSidebar}
        onToggleRightPanel={toggleRightPanel}
        onOpenPalette={() => setPaletteOpen(true)}
        headerInTabs={headerInTabs}
        main={
          <WorkspaceMain
            api={api}
            socket={socket}
            server={server}
            connection={connection}
            auth={auth}
            relayed={relayed}
            activeId={activeId}
            active={active}
            autoRoute={autoRoute}
            automationTabRoute={automationTabRoute}
            memoriesOpen={memoriesOpen}
            automations={automations}
            projects={personal.allProjects}
            sessions={data.sessions}
            models={slash.models}
            commands={slash.commands}
            select={select}
            openAutomations={handleOpenAutomations}
            onOpenMenu={() => (desktop ? toggleSidebar() : setDrawerOpen(true))}
            onEditServer={editServer}
            onNewSession={() => setCreating('session')}
            onCreateFirstBot={setup.supported && !bots.loading && bots.bots.length === 0 ? setup.start : undefined}
            draft={autoRoute ? null : draft.draft}
            draftLabel={draft.draft ? draftLabel(draft.draft, tree.workspaces, data.projects) : null}
            onNewDraft={(model) => (layoutWorkspaceId ? draft.openInWorkspace(layoutWorkspaceId, model) : setCreating('session'))}
            onDiscardDraft={draft.discard}
            onDraftCreated={onDraftCreated}
            onSessionChanged={data.upsertSession}
            layout={layoutShell}
            desktop={desktop}
            layoutWorkspace={layoutWorkspace ? { projectId: layoutWorkspace.project_id, path: layoutWorkspace.path } : null}
            tabChrome={{
              leading: <SidebarToggleButton open={panels.sidebar_open} onToggle={toggleSidebar} />,
              trailing: (
                <TrailingWindowControls
                  onOpenPalette={() => setPaletteOpen(true)}
                  rightPanelOpen={panels.right_panel_open}
                  onToggleRightPanel={reviewWorkspaceId ? toggleRightPanel : undefined}
                />
              ),
            }}
            pinnedTabsShell={pinnedTabsShell}
            onSessionDeleted={(id) => {
              layoutShell?.closeSession(id);
              const nextPinned = removePinnedSession(ui.pinnedTabs, id);
              if (nextPinned !== ui.pinnedTabs) ui.update({ pinned_tabs: nextPinned });
              data.removeSession(id);
              select(null);
            }}
            botBySessionId={bots.botBySessionId}
            botActions={botActions}
            combineJobBySessionId={combine.jobBySessionId}
            onResumeCombine={(jobId) => {
              void combine.resumeJob(jobId).catch(() => undefined);
            }}
            onCancelCombine={(jobId) => {
              void combine.cancelJob(jobId).catch(() => undefined);
            }}
          />
        }
        rightPanel={
          reviewWorkspaceId ? (
            <WorkspaceRightPanel
              workspaceId={reviewWorkspaceId}
              api={api}
              baseBranch={activeWorkspace?.base_ref ?? undefined}
              initialTab={panels.right_panel_tab}
              onClose={toggleRightPanel}
              focusedSessionId={activeId}
              onOpenSession={(id) => actions.openSession(id, reviewWorkspaceId)}
              onSendToAgent={active ? actions.sendToAgent : undefined}
            />
          ) : null
        }
      />
      )}
      <WorkspaceDialogs
        api={api}
        socket={socket}
        server={server}
        version={version}
        connection={connection}
        auth={auth}
        relayed={relayed}
        projects={data.projects}
        models={data.models}
        activeProjectId={active?.project_id}
        paletteOpen={paletteOpen}
        paletteItems={paletteItems}
        onClosePalette={() => setPaletteOpen(false)}
        newWorkspace={actions.dialog}
        onSubmitNewWorkspace={actions.submitNewWorkspace}
        onCloseNewWorkspace={actions.closeNewWorkspace}
        creating={creating}
        onCloseCreating={() => setCreating(null)}
        onSessionPicked={onSessionPicked}
        onProjectCreated={data.refresh}
        addingServer={addingServer}
        onCloseAddServer={() => setAddingServer(false)}
        onAddServer={onAddServer}
        editingServer={editingServer}
        onCloseEditServer={() => setEditingServer(false)}
        onUpdateServer={onUpdateServer}
        settingsOpen={settingsOpen}
        settingsInitialSection={settingsInitialSection}
        ui={ui}
        activeSessionId={activeId}
        onOpenAutomations={() => handleOpenAutomations({ kind: 'list' })}
        onCloseSettings={() => {
          setSettingsOpen(false);
          setSettingsInitialSection(undefined);
        }}
        onManageServers={onSwitchServer}
      />
      <CreateBotDialog
        open={createBotProjectId !== null || creatingPersonalBot || forkingBot !== null}
        personal={creatingPersonalBot}
        forkFrom={forkingBot}
        api={api}
        projectLabel={
          data.projects.find((p) => p.id === (forkingBot?.project_id ?? createBotProjectId))?.name
        }
        models={data.models}
        // Unknown with no bots yet; an older daemon lists them without the field.
        contextSupported={bots.bots.length === 0 || bots.bots.some((b) => b.context_enabled !== undefined)}
        quotaResumeSupported={bots.bots.length === 0 || bots.bots.some((b) => b.quota_resume_enabled !== undefined)}
        pending={creatingBot}
        error={createBotError}
        onSubmit={handleCreateBotSubmit}
        onCancel={() => {
          if (creatingBot) return;
          setCreateBotProjectId(null);
          setCreatingPersonalBot(false);
          setForkingBot(null);
        }}
      />
      <Toaster />
    </BotPreferencesProvider>
    </PromptSeenContext.Provider>
  );
}
