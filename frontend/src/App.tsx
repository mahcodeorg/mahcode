import { useCallback, useEffect, useState } from 'react';
import { ApiClient } from './api/http';
import { ServersScreen } from './components/servers/ServersScreen';
import { Workspace } from './components/layout/Workspace';
import { Spinner } from './components/ui/primitives';
import {
  addServer,
  browserStore,
  loadSelectedServerId,
  loadServers,
  removeServer,
  saveSelectedServerId,
  saveServers,
  updateServer,
  type ServerConfig,
  type ServerDraft,
} from './store/servers';

interface Connection {
  server: ServerConfig;
  version: string;
}

export function App() {
  const store = browserStore();
  const [servers, setServers] = useState<ServerConfig[]>(() => loadServers(store));
  const [connection, setConnection] = useState<Connection | null>(null);
  const [restoring, setRestoring] = useState(() => loadSelectedServerId(store) !== null);

  const persist = useCallback(
    (next: ServerConfig[]) => {
      setServers(next);
      saveServers(store, next);
    },
    [store],
  );

  // Re-enter the last used server if it is still reachable.
  useEffect(() => {
    const id = loadSelectedServerId(store);
    const server = id ? servers.find((s) => s.id === id) : undefined;
    if (!server) {
      setRestoring(false);
      return;
    }
    let cancelled = false;
    new ApiClient(server)
      .health()
      .then((health) => {
        if (!cancelled) setConnection({ server, version: health.version });
      })
      .catch(() => undefined)
      .finally(() => {
        if (!cancelled) setRestoring(false);
      });
    return () => {
      cancelled = true;
    };
  }, []);

  const connect = (server: ServerConfig, version: string) => {
    saveSelectedServerId(store, server.id);
    setConnection({ server, version });
  };

  const disconnect = () => {
    saveSelectedServerId(store, null);
    setConnection(null);
  };

  if (restoring) {
    return (
      <div className="app-shell flex items-center justify-center text-muted">
        <Spinner className="h-5 w-5" />
      </div>
    );
  }

  if (connection) {
    return (
      <Workspace
        key={connection.server.id}
        server={connection.server}
        version={connection.version}
        onSwitchServer={disconnect}
      />
    );
  }

  return (
    <ServersScreen
      servers={servers}
      onAdd={(draft: ServerDraft) => persist(addServer(servers, draft))}
      onUpdate={(id, draft) => persist(updateServer(servers, id, draft))}
      onDelete={(id) => persist(removeServer(servers, id))}
      onConnect={connect}
    />
  );
}
