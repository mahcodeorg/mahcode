import { clsx } from 'clsx';
import { Menu, MessageSquarePlus } from 'lucide-react';
import { useCallback, useEffect, useMemo, useState } from 'react';
import { ApiClient } from '../../api/http';
import type { SessionRecord } from '../../api/types';
import { MahcodeSocket, type ConnectionState } from '../../api/ws';
import { useWorkspaceData } from '../../session/useWorkspaceData';
import type { ServerConfig } from '../../store/servers';
import { SessionView } from '../session/SessionView';
import { Button, IconButton, Spinner } from '../ui/primitives';
import { NewSessionDialog } from './NewSessionDialog';
import { Sidebar } from './Sidebar';

function sessionFromHash(): string | null {
  const match = /^#\/s\/([0-9a-f-]{36})$/i.exec(window.location.hash);
  return match?.[1] ?? null;
}

export function Workspace({
  server,
  version,
  onSwitchServer,
}: {
  server: ServerConfig;
  version: string;
  onSwitchServer: () => void;
}) {
  const api = useMemo(() => new ApiClient(server), [server]);
  const [socket, setSocket] = useState<MahcodeSocket | null>(null);

  useEffect(() => {
    const next = new MahcodeSocket(server.baseUrl, server.token);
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
  return <WorkspaceInner api={api} socket={socket} server={server} version={version} onSwitchServer={onSwitchServer} />;
}

function WorkspaceInner({
  api,
  socket,
  server,
  version,
  onSwitchServer,
}: {
  api: ApiClient;
  socket: MahcodeSocket;
  server: ServerConfig;
  version: string;
  onSwitchServer: () => void;
}) {
  const data = useWorkspaceData(api, socket);
  const [activeId, setActiveId] = useState<string | null>(sessionFromHash);
  const [drawerOpen, setDrawerOpen] = useState(false);
  const [collapsed, setCollapsed] = useState(false);
  const [creating, setCreating] = useState(false);
  const [connection, setConnection] = useState<ConnectionState>(socket.connectionState);

  useEffect(() => socket.onState((state) => setConnection(state)), [socket]);

  const select = useCallback((id: string | null) => {
    setActiveId(id);
    setDrawerOpen(false);
    try {
      window.history.replaceState(null, '', id ? `#/s/${id}` : '#/');
    } catch {
      /* sandboxed contexts may block history access */
    }
  }, []);

  useEffect(() => {
    const onHash = () => setActiveId(sessionFromHash());
    window.addEventListener('hashchange', onHash);
    return () => window.removeEventListener('hashchange', onHash);
  }, []);

  const active = data.sessions.find((s) => s.id === activeId) ?? null;

  const onCreated = (session: SessionRecord) => {
    data.upsertSession(session);
    setCreating(false);
    select(session.id);
  };

  const sidebar = (
    <Sidebar
      server={server}
      version={version}
      connection={connection}
      projects={data.projects}
      sessions={data.sessions}
      loading={data.loading}
      error={data.error}
      activeId={activeId}
      onSelect={select}
      onNew={() => setCreating(true)}
      onRefresh={data.refresh}
      onSwitchServer={onSwitchServer}
      onCollapse={() => (drawerOpen ? setDrawerOpen(false) : setCollapsed(true))}
    />
  );

  return (
    <div className="app-shell flex overflow-hidden">
      {/* Desktop sidebar */}
      <aside className={clsx('hidden w-72 shrink-0 border-r border-border bg-surface lg:flex', collapsed && 'lg:hidden')}>{sidebar}</aside>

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
        {activeId ? (
          <SessionView
            key={activeId}
            api={api}
            socket={socket}
            server={server}
            sessionId={activeId}
            record={active}
            models={data.models}
            connection={connection}
            onOpenMenu={() => setDrawerOpen(true)}
            onExpandSidebar={collapsed ? () => setCollapsed(false) : undefined}
            onSessionChanged={data.upsertSession}
          />
        ) : (
          <EmptyState
            onMenu={() => setDrawerOpen(true)}
            onExpand={collapsed ? () => setCollapsed(false) : undefined}
            onNew={() => setCreating(true)}
          />
        )}
      </main>

      {creating && (
        <NewSessionDialog
          api={api}
          projects={data.projects}
          defaultProjectId={active?.project_id}
          onClose={() => setCreating(false)}
          onCreated={onCreated}
          onProjectCreated={data.refresh}
        />
      )}
    </div>
  );
}

function EmptyState({ onMenu, onExpand, onNew }: { onMenu: () => void; onExpand?: () => void; onNew: () => void }) {
  return (
    <div className="flex flex-1 flex-col">
      <div className="pt-safe flex items-center px-2 lg:hidden">
        <IconButton label="Open menu" onClick={onMenu}>
          <Menu className="h-5 w-5" />
        </IconButton>
      </div>
      {onExpand && (
        <div className="hidden px-2 pt-2 lg:block">
          <IconButton label="Show sidebar" onClick={onExpand}>
            <Menu className="h-5 w-5" />
          </IconButton>
        </div>
      )}
      <div className="flex flex-1 flex-col items-center justify-center gap-4 px-6 text-center">
        <p className="text-lg font-medium">What are we building?</p>
        <p className="max-w-sm text-sm text-muted">Pick a session from the list or start a new one in a project.</p>
        <Button variant="primary" onClick={onNew}>
          <MessageSquarePlus className="h-4 w-4" /> New session
        </Button>
      </div>
    </div>
  );
}
