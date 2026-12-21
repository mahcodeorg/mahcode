import { Suspense, lazy, useCallback, useEffect, useMemo, useState } from 'react';
import type { ApiClient } from '../../api/http';
import { apiClientFor, transportFor } from '../../api/transportFor';
import type { SessionRecord } from '../../api/types';
import { MahcodeSocket, type ConnectionState } from '../../api/ws';
import { useAuthState } from '../../session/useAuthState';
import { FavoriteModelsContext, useFavoriteModels } from '../../session/useFavoriteModels';
import { useWorkspaceData } from '../../session/useWorkspaceData';
import type { ServerConfig, ServerDraft } from '../../store/servers';
import { toggleCollapsed } from '../../store/sidebarPrefs';
import { DESKTOP_QUERY, useMediaQuery } from '../../workspace/useMediaQuery';
import { useSessionRoute } from '../../workspace/useSessionRoute';
import { useShellActions } from '../../workspace/useShellActions';
import { useSidebarActions } from '../../workspace/useSidebarActions';
import { useShellShortcuts } from '../../workspace/useShellShortcuts';
import { consumeEditRequest } from '../../workspace/hostNavigation';
import { useHostShell } from '../../workspace/useHostShell';
import { useUiStateSync } from '../../workspace/useUiStateSync';
import { useWorkspaceTree } from '../../workspace/useWorkspaceTree';
import { useLayoutShell } from '../../workspace/useLayoutShell';
import { useAutomations } from '../automations/useAutomations';
import { buildPaletteItems } from '../palette/buildPaletteItems';
import { Spinner } from '../ui/primitives';
import { Toaster } from '../ui/Toast';
import { useSidebarWidth } from './SidebarResizer';
import { ServerTabs } from './sidebar/ServerTabs';
import { HostAddRow } from '../sidebar/HostAddRow';
import { ShellSidebar } from './ShellSidebar';
import { useServerTabs } from './useServerTabs';
import { useWorkspaceCommands } from './useWorkspaceCommands';
import { WorkspaceDialogs } from './WorkspaceDialogs';
import { WorkspaceMain } from './WorkspaceMain';
import { WorkspaceView } from './WorkspaceView';

const RightPanel = lazy(() => import('../review/RightPanel').then((m) => ({ default: m.RightPanel })));

interface WorkspaceProps {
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

export function Workspace(props: WorkspaceProps) {
  const { server } = props;
  const api = useMemo(() => apiClientFor(server), [server]);
  const favoriteModels = useFavoriteModels(api, server.id);
  const [socket, setSocket] = useState<MahcodeSocket | null>(null);

  useEffect(() => {
    const next = new MahcodeSocket(server.baseUrl, server.token, { serverId: server.id, transport: transportFor(server) });
    next.connect();
    setSocket(next);
    const onVisible = () => {
      if (document.visibilityState === 'visible') next.reconnectNow();
    };
    document.addEventListener('visibilitychange', onVisible);
    window.addEventListener('online', onVisible);
    return () => {
      document.removeEventListener('visibilitychange', onVisible);
      window.removeEventListener('online', onVisible);
      next.dispose();
    };
  }, [server]);

  if (!socket) {
    return (
      <div className="app-shell flex items-center justify-center text-muted">
        <Spinner className="h-5 w-5" />
      </div>
    );
  }
  return (
    <FavoriteModelsContext.Provider value={favoriteModels}>
      <WorkspaceInner {...props} api={api} socket={socket} />
    </FavoriteModelsContext.Provider>
  );
}

function WorkspaceInner({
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
  const automations = useAutomations(api, socket);
  const desktop = useMediaQuery(DESKTOP_QUERY);
  const sidebarWidth = useSidebarWidth();
  const ui = useUiStateSync(api, socket);
  const tree = useWorkspaceTree(api, socket, data.projects, data.patchSession);
  const [drawerOpen, setDrawerOpen] = useState(false);
  const closeDrawer = useCallback(() => setDrawerOpen(false), []);
  const [paletteOpen, setPaletteOpen] = useState(false);
  const [creating, setCreating] = useState<null | 'session' | 'project'>(null);
  const [connection, setConnection] = useState<ConnectionState>(socket.connectionState);
  const auth = useAuthState(server.id);
  const [editingServer, setEditingServer] = useState(false);
  const [addingServer, setAddingServer] = useState(false);
  const [settingsOpen, setSettingsOpen] = useState(false);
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
  const { activeId, autoRoute, select, openAutomations } = useSessionRoute(server.id, socket, loadedIds, closeDrawer);
  const active = data.sessions.find((s) => s.id === activeId) ?? null;
  const activeWorkspaceId = active?.workspace_id ?? ui.activeWorkspaceId;
  const activeWorkspace = tree.workspaces.find((w) => w.id === activeWorkspaceId) ?? null;

  const layoutShell = useLayoutShell({
    api,
    socket,
    desktop,
    workspaceId: activeWorkspaceId,
    activeId,
    sessions: data.sessions,
    sessionsLoaded: loadedIds !== null,
    select,
  });

  const setActiveWorkspace = useCallback(
    (id: string | null) => ui.update({ active_workspace_id: id }),
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [ui.update],
  );
  // Keep the synced active workspace on the open session's workspace.
  useEffect(() => {
    const id = active?.workspace_id;
    if (ui.ready && id && id !== ui.activeWorkspaceId) setActiveWorkspace(id);
  }, [ui.ready, active?.workspace_id, ui.activeWorkspaceId, setActiveWorkspace]);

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
    revealSidebar: () => (desktop ? ui.update({ prefs: { panels: { sidebar_open: true } } }) : setDrawerOpen(true)),
    exit: onSwitchServer,
  });

  const { panels } = ui.prefs;
  const toggleSidebar = useCallback(
    () => (desktop ? ui.update({ prefs: { panels: { sidebar_open: !panels.sidebar_open } } }) : setDrawerOpen((o) => !o)),
    [desktop, ui, panels.sidebar_open],
  );
  const toggleRightPanel = useCallback(
    () => ui.update({ prefs: { panels: { right_panel_open: !panels.right_panel_open } } }),
    [ui, panels.right_panel_open],
  );
  useShellShortcuts({
    palette: () => setPaletteOpen((o) => !o),
    'new-workspace': () => actions.openNewWorkspace(active?.project_id),
    'toggle-sidebar': toggleSidebar,
    'toggle-right-panel': desktop ? toggleRightPanel : undefined,
  });

  const openSettings = () => {
    setDrawerOpen(false);
    setSettingsOpen(true);
  };
  const paletteItems = useMemo(
    () =>
      buildPaletteItems({
        projects: data.projects,
        workspaces: tree.workspaces,
        sessions: data.sessions.filter((s) => !s.parent_session_id),
        onSelectWorkspace: (id) => actions.openWorkspace(id),
        onSelectSession: (id, workspaceId, openInSplit) => {
          if (openInSplit && desktop && workspaceId === activeWorkspaceId) layoutShell?.openSession(id, { split: true });
          actions.openSession(id, workspaceId);
        },
        onSelectProject: (projectId) => {
          const own = tree.workspaces.filter((w) => w.project_id === projectId);
          const target = own.find((w) => w.kind === 'primary') ?? own[0];
          if (target) actions.openWorkspace(target.id);
        },
        onNewWorkspace: () => actions.openNewWorkspace(),
        onToggleSidebar: toggleSidebar,
        onToggleRightPanel: desktop ? toggleRightPanel : undefined,
        onOpenSettings: () => setSettingsOpen(true),
      }),
    [data.projects, data.sessions, tree.workspaces, actions, toggleSidebar, toggleRightPanel, desktop, layoutShell, activeWorkspaceId],
  );

  const treeSessions = useMemo(
    () => data.sessions.filter((s) => !s.parent_session_id && !s.owner_session_id),
    [data.sessions],
  );
  const hostShell = useHostShell({
    servers,
    server,
    api,
    desktop,
    connection,
    probes: serverTabs.probes,
    projects: data.projects,
    workspaces: tree.workspaces,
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
  // "Edit server" chosen on this host's header while another host was active.
  useEffect(() => {
    if (consumeEditRequest(server.id)) editServer();
  }, [server.id, editServer]);
  const hostHeaders = hostShell.sections !== undefined;
  const sidebar = (
    <ShellSidebar
      hostRow={
        hostHeaders ? (
          <HostAddRow onAdd={() => setAddingServer(true)} onPair={onPair ?? onSwitchServer} onManage={onSwitchServer} />
        ) : undefined
      }
      serverTabs={
        onSelectServer &&
        !hostHeaders && (
          <ServerTabs
            tabs={serverTabs.tabs}
            mac={serverTabs.mac}
            onSelect={selectServer}
            onAddServer={() => setAddingServer(true)}
            onPair={onPair ?? onSwitchServer}
            onManage={onSwitchServer}
          />
        )
      }
      tree={{
        hostSections: hostShell.sections,
        hostActions: hostShell.actions,
        onSelectHostSession: hostShell.onSelectHostSession,
        onSelectHostWorkspace: hostShell.onSelectHostWorkspace,
        projects: data.projects,
        workspaces: tree.workspaces,
        sessions: treeSessions,
        prefs: ui.prefs.sidebar,
        activeWorkspaceId,
        activeSessionId: activeId,
        onSelectWorkspace: actions.openWorkspace,
        onSelectSession: (workspaceId, sessionId) => actions.openSession(sessionId, workspaceId),
        actions: sidebarActions,
        onDropSession: actions.moveSession,
        onToggleCollapsed: (key) => ui.update({ prefs: { sidebar: { collapsed: toggleCollapsed(ui.prefs, key).sidebar.collapsed } } }),
        onOpenPalette: () => {
          setDrawerOpen(false);
          setPaletteOpen(true);
        },
        onNewWorkspace: actions.openNewWorkspace,
      }}
      footer={{
        prefs: ui.prefs.sidebar,
        error: data.error ?? tree.error,
        automationsActive: autoRoute !== null,
        onChangePrefs: (patch) => ui.update({ prefs: { sidebar: patch } }),
        onRefresh: () => {
          data.refresh();
          tree.refresh();
        },
        onAutomations: () => openAutomations({ kind: 'list' }),
        onAddProject: () => {
          setDrawerOpen(false);
          setCreating('project');
        },
        onOpenSettings: openSettings,
      }}
    />
  );

  const onSessionCreated = (session: SessionRecord) => {
    data.upsertSession(session);
    setCreating(null);
    select(session.id);
  };
  const title = autoRoute ? 'Automations' : active ? active.title?.trim() || 'Untitled session' : server.name;
  const branch = activeWorkspace?.git?.branch;
  const subtitle = activeWorkspace && !autoRoute ? [activeWorkspace.display_name || activeWorkspace.name, branch].filter(Boolean).join(' · ') : undefined;

  return (
    <>
      <WorkspaceView
        desktop={desktop}
        sidebarOpen={panels.sidebar_open}
        sidebarWidth={sidebarWidth.width}
        onResizeSidebar={sidebarWidth.setWidth}
        drawerOpen={drawerOpen}
        onCloseDrawer={closeDrawer}
        rightPanelOpen={panels.right_panel_open}
        rightPanelWidth={panels.right_panel_width}
        statusBarVisible={panels.status_bar_visible}
        title={title}
        subtitle={subtitle}
        connection={connection}
        serverName={server.name}
        version={version}
        sessions={data.sessions}
        activeWorkspace={activeWorkspace}
        sidebar={sidebar}
        onToggleSidebar={toggleSidebar}
        onToggleRightPanel={toggleRightPanel}
        onOpenPalette={() => setPaletteOpen(true)}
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
            automations={automations}
            projects={data.projects}
            sessions={data.sessions}
            models={slash.models}
            commands={slash.commands}
            select={select}
            openAutomations={openAutomations}
            onOpenMenu={() => (desktop ? toggleSidebar() : setDrawerOpen(true))}
            onEditServer={editServer}
            onNewSession={() => setCreating('session')}
            onSessionChanged={data.upsertSession}
            layout={layoutShell}
            desktop={desktop}
            onSessionDeleted={(id) => {
              layoutShell?.closeSession(id);
              data.removeSession(id);
              select(null);
            }}
          />
        }
        rightPanel={
          activeWorkspaceId ? (
            <Suspense fallback={null}>
              <RightPanel
                key={activeWorkspaceId}
                workspaceId={activeWorkspaceId}
                client={api.workspaceClient()}
                baseBranch={activeWorkspace?.base_ref ?? undefined}
                initialTab={panels.right_panel_tab}
                onClose={toggleRightPanel}
                onSendToAgent={active ? actions.sendToAgent : undefined}
              />
            </Suspense>
          ) : null
        }
      />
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
        onSessionCreated={onSessionCreated}
        onProjectCreated={data.refresh}
        addingServer={addingServer}
        onCloseAddServer={() => setAddingServer(false)}
        onAddServer={onAddServer}
        editingServer={editingServer}
        onCloseEditServer={() => setEditingServer(false)}
        onUpdateServer={onUpdateServer}
        settingsOpen={settingsOpen}
        onCloseSettings={() => setSettingsOpen(false)}
        onManageServers={onSwitchServer}
      />
      <Toaster />
    </>
  );
}
