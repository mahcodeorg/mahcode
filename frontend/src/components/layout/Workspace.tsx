import { clsx } from 'clsx';
import { Suspense, lazy, useCallback, useEffect, useMemo, useState } from 'react';
import type { ApiClient } from '../../api/http';
import { apiClientFor, transportFor } from '../../api/transportFor';
import type { ProjectRecord, SessionRecord } from '../../api/types';
import { MahcodeSocket, type ConnectionState } from '../../api/ws';
import { copyText } from '../../lib/clipboard';
import { resumeCommand } from '../../lib/sessionLabels';
import { createSessionIn } from '../../session/newSession';
import { removeProject } from '../../session/projectActions';
import { useSessionActions } from '../../session/useSessionActions';
import { useUnread } from '../../session/useUnread';
import { useAuthState } from '../../session/useAuthState';
import { FavoriteModelsContext, useFavoriteModels } from '../../session/useFavoriteModels';
import { useWorkspaceData } from '../../session/useWorkspaceData';
import { automationHash, parseAutomationHash, type AutomationRoute } from '../../lib/automations/route';
import { useAutomations } from '../automations/useAutomations';
import { browserStore, type ServerConfig, type ServerDraft } from '../../store/servers';
import { initialSession, isStaleSession, rememberSession } from '../../store/lastSession';
import { AuthNotice } from '../servers/AuthNotice';
import { SessionView } from '../session/SessionView';
import { Spinner } from '../ui/primitives';
import { toast, Toaster } from '../ui/Toast';
import { EmptyState } from './EmptyState';
import { useWorkspaceCommands } from './useWorkspaceCommands';
import { Sidebar } from './Sidebar';
import { SidebarResizer, useSidebarWidth } from './SidebarResizer';
import { ServerTabs } from './sidebar/ServerTabs';
import { useServerTabs } from './useServerTabs';
import type { RowHandlers } from './sidebar/rowHandlers';

const AutomationsView = lazy(() => import('../automations/AutomationsView').then((m) => ({ default: m.AutomationsView })));
const NewSessionDialog = lazy(() => import('./NewSessionDialog').then((m) => ({ default: m.NewSessionDialog })));
const RelayDevices = lazy(() => import('../servers/RelayDevices').then((m) => ({ default: m.RelayDevices })));
const ServerForm = lazy(() => import('../servers/ServerForm').then((m) => ({ default: m.ServerForm })));
const SettingsDialog = lazy(() => import('../settings/SettingsDialog').then((m) => ({ default: m.SettingsDialog })));

function sessionFromHash(): string | null {
  const match = /^#\/s\/([0-9a-f-]{36})$/i.exec(window.location.hash);
  return match?.[1] ?? null;
}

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
}: WorkspaceProps & { api: ApiClient; socket: MahcodeSocket }) {
  const data = useWorkspaceData(api, socket, server.id);
  const automations = useAutomations(api, socket);
  const [autoRoute, setAutoRoute] = useState<AutomationRoute | null>(() => parseAutomationHash(window.location.hash));
  const [activeId, setActiveId] = useState<string | null>(() =>
    autoRoute ? null : initialSession(browserStore(), server.id, sessionFromHash()),
  );
  const [drawerOpen, setDrawerOpen] = useState(false);
  const [collapsed, setCollapsed] = useState(false);
  const sidebarWidth = useSidebarWidth();
  const [creating, setCreating] = useState<null | 'session' | 'project'>(null);
  const [creatingIn, setCreatingIn] = useState<string | null>(null);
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

  const select = useCallback(
    (id: string | null) => {
      setActiveId(id);
      setAutoRoute(null);
      setDrawerOpen(false);
      rememberSession(browserStore(), server.id, id);
      try {
        window.history.replaceState(null, '', id ? `#/s/${id}` : '#/');
      } catch {
        /* sandboxed contexts may block history access */
      }
    },
    [server.id],
  );

  // Automations view in the main pane; the last session stays remembered.
  const openAutomations = useCallback((route: AutomationRoute) => {
    setAutoRoute(route);
    setActiveId(null);
    setDrawerOpen(false);
    try {
      window.history.replaceState(null, '', automationHash(route));
    } catch {
      /* sandboxed contexts may block history access */
    }
  }, []);

  // Sync the URL hash with the session restored for this server.
  useEffect(() => {
    if (activeId && sessionFromHash() !== activeId) select(activeId);
    // Mount only: later changes go through `select`.
  }, []);

  useEffect(() => {
    const onHash = () => {
      const route = parseAutomationHash(window.location.hash);
      setAutoRoute(route);
      if (route) {
        setActiveId(null);
        return;
      }
      const id = sessionFromHash();
      setActiveId(id);
      rememberSession(browserStore(), server.id, id);
    };
    window.addEventListener('hashchange', onHash);
    return () => window.removeEventListener('hashchange', onHash);
  }, [server.id]);

  const active = data.sessions.find((s) => s.id === activeId) ?? null;

  // A remembered or hash session that does not exist on this server (deleted
  // meanwhile, or another server's id) falls back to the empty state.
  const loadedIds = useMemo(
    () => (data.loading || data.error ? null : data.sessions.map((s) => s.id)),
    [data.loading, data.error, data.sessions],
  );
  useEffect(() => {
    if (isStaleSession(activeId, loadedIds)) select(null);
  }, [activeId, loadedIds, select]);

  const onCreated = (session: SessionRecord) => {
    data.upsertSession(session);
    setCreating(null);
    select(session.id);
  };

  // A session deleted elsewhere (TUI, another client) that is open here.
  useEffect(
    () =>
      socket.onMessage((message) => {
        if (message.kind === 'event' && message.type === 'session_deleted' && message.session_id === activeId) select(null);
      }),
    [socket, activeId, select],
  );

  const unread = useUnread(server.id, data.sessions, activeId, !data.loading);
  const { isUnread, markRead } = unread;
  const onUpdated = useCallback(
    (before: SessionRecord, after: SessionRecord) => {
      // Our own rename/pin bumps `updated_at`; that should not flag it unread.
      if (!isUnread(before)) markRead(after);
    },
    [isUnread, markRead],
  );
  const onDeleted = useCallback((id: string) => id === activeId && select(null), [activeId, select]);
  const actions = useSessionActions({ api, data, onUpdated, onDeleted });
  // Slash commands from the composer (`/new`, `/sessions`, `/refresh-models`, `/exit`).
  const revealSidebar = useCallback(() => {
    if (window.matchMedia('(min-width: 1024px)').matches) setCollapsed(false);
    else setDrawerOpen(true);
  }, []);
  const slash = useWorkspaceCommands({
    api,
    baseModels: data.models,
    active,
    upsertSession: data.upsertSession,
    select,
    revealSidebar,
    exit: onSwitchServer,
  });

  const handlers = useMemo<RowHandlers>(
    () => ({
      select,
      ...unread,
      ...actions,
      automationName: (id) => automations.names.get(id),
      copyId: (s) => void copyText(s.id).then((ok) => toast(ok ? 'Session ID copied' : 'Could not copy', ok ? 'info' : 'error')),
      copyResume: (s) => {
        const origin = typeof window === 'undefined' ? null : window.location.origin;
        void copyText(resumeCommand(s.id, server.baseUrl, origin)).then((ok) =>
          toast(ok ? 'Resume command copied' : 'Could not copy', ok ? 'info' : 'error'),
        );
      },
    }),
    [select, unread, actions, server.baseUrl, automations.names],
  );

  const newInProject = async (projectId: string) => {
    if (creatingIn) return;
    setCreatingIn(projectId);
    try {
      onCreated(await createSessionIn(api, projectId));
    } catch (error) {
      toast(`Could not create session: ${(error as Error).message}`, 'error');
    } finally {
      setCreatingIn(null);
    }
  };

  const onRemoveProject = (project: ProjectRecord) =>
    removeProject(project, {
      deleteProject: (id) => api.deleteProject(id),
      removeSession: data.removeSession,
      refresh: data.refresh,
      onActiveDeleted: () => select(null),
      activeId,
      notify: toast,
    });

  const sidebar = (
    <Sidebar
      serverTabs={
        onSelectServer && (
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
      server={server}
      version={version}
      connection={connection}
      auth={auth}
      projects={data.projects}
      sessions={data.sessions}
      loading={data.loading}
      error={data.error}
      activeId={activeId}
      handlers={handlers}
      creatingIn={creatingIn}
      onNew={() => setCreating('session')}
      onNewProject={() => setCreating('project')}
      onNewInProject={(projectId) => void newInProject(projectId)}
      onRemoveProject={onRemoveProject}
      onRefresh={data.refresh}
      onOpenSettings={() => {
        setDrawerOpen(false);
        setSettingsOpen(true);
      }}
      onCollapse={() => (drawerOpen ? setDrawerOpen(false) : setCollapsed(true))}
      onAutomations={() => openAutomations({ kind: 'list' })}
      automationsActive={autoRoute !== null}
    />
  );

  return (
    <div className="app-shell flex overflow-hidden">
      {/* Desktop sidebar */}
      <aside
        className={clsx('relative hidden shrink-0 border-r border-border bg-surface lg:flex', collapsed && 'lg:hidden')}
        style={{ width: sidebarWidth.width }}
      >
        {sidebar}
        <SidebarResizer width={sidebarWidth.width} onResize={sidebarWidth.setWidth} />
      </aside>

      {/* Mobile drawer */}
      <div className={clsx('fixed inset-0 z-drawer lg:hidden', drawerOpen ? 'pointer-events-auto' : 'pointer-events-none')} aria-hidden={!drawerOpen}>
        <button
          type="button"
          aria-label="Close menu"
          tabIndex={drawerOpen ? 0 : -1}
          className={clsx('absolute inset-0 bg-black/40 transition-opacity', drawerOpen ? 'opacity-100' : 'opacity-0')}
          onClick={() => setDrawerOpen(false)}
        />
        <aside
          className={clsx(
            'absolute inset-y-0 left-0 flex w-[85%] max-w-[320px] border-r border-border bg-surface shadow-xl transition-transform duration-200',
            drawerOpen ? 'translate-x-0' : '-translate-x-full',
          )}
          style={{ paddingLeft: 'var(--safe-left)' }}
        >
          {drawerOpen && sidebar}
        </aside>
      </div>

      <main className="flex min-w-0 flex-1 flex-col">
        {autoRoute ? (
          <Suspense
            fallback={
              <div className="flex flex-1 items-center justify-center text-muted">
                <Spinner className="h-5 w-5" />
              </div>
            }
          >
            <AutomationsView
              api={api}
              socket={socket}
              route={autoRoute}
              model={automations}
              projects={data.projects}
              models={data.models}
              navigate={openAutomations}
              onOpenSession={select}
              onOpenMenu={() => setDrawerOpen(true)}
              onExpandSidebar={collapsed ? () => setCollapsed(false) : undefined}
            />
          </Suspense>
        ) : activeId ? (
          <SessionView
            key={activeId}
            api={api}
            socket={socket}
            server={server}
            sessionId={activeId}
            record={active}
            models={slash.models}
            connection={connection}
            auth={auth}
            onEditServer={editServer}
            onOpenMenu={() => setDrawerOpen(true)}
            onExpandSidebar={collapsed ? () => setCollapsed(false) : undefined}
            onSessionChanged={data.upsertSession}
            onSelectSession={select}
            projectPath={data.projects.find((p) => p.id === active?.project_id)?.path ?? null}
            commands={slash.commands}
            automation={
              active?.automation_id
                ? {
                    name: automations.names.get(active.automation_id) ?? 'an automation',
                    onOpen: () => openAutomations({ kind: 'detail', id: active.automation_id! }),
                  }
                : null
            }
            attachedSessions={data.sessions}
            ownerSession={(() => {
              const owner = active?.owner_session_id
                ? data.sessions.find((s) => s.id === active.owner_session_id)
                : null;
              return owner
                ? {
                    title: owner.title?.trim() || owner.agent || 'owner session',
                    onOpen: () => select(owner.id),
                  }
                : null;
            })()}
            onDeleted={(id) => {
              data.removeSession(id);
              select(null);
            }}
          />
        ) : (
          <EmptyState
            notice={<AuthNotice state={auth.state} now={auth.now} relay={relayed} onEditServer={editServer} />}
            onMenu={() => setDrawerOpen(true)}
            onExpand={collapsed ? () => setCollapsed(false) : undefined}
            onNew={() => setCreating('session')}
          />
        )}
      </main>

      <Suspense fallback={null}>
        {creating && (
          <NewSessionDialog
            api={api}
            projects={data.projects}
            defaultProjectId={active?.project_id}
            registerProject={creating === 'project'}
            onClose={() => setCreating(null)}
            onCreated={onCreated}
            onProjectCreated={data.refresh}
          />
        )}
        {addingServer && (
          <ServerForm
            onClose={() => setAddingServer(false)}
            onSave={(draft) => {
              setAddingServer(false);
              onAddServer?.(draft);
            }}
          />
        )}
        {editingServer && relayed && <RelayDevices api={api} serverName={server.name} onClose={() => setEditingServer(false)} />}
        {editingServer && !relayed && (
          <ServerForm
            initial={server}
            notice={auth.state.kind === 'token_rejected' ? 'The server rejected this token. Enter a valid token to reconnect.' : undefined}
            onClose={() => setEditingServer(false)}
            onSave={(draft) => {
              setEditingServer(false);
              onUpdateServer(draft);
            }}
          />
        )}
        {settingsOpen && (
          <SettingsDialog
            server={server}
            version={version}
            connection={connection}
            api={api}
            socket={socket}
            models={data.models}
            projects={data.projects}
            onClose={() => setSettingsOpen(false)}
            onManageServers={onSwitchServer}
          />
        )}
      </Suspense>
      <Toaster />
    </div>
  );
}
