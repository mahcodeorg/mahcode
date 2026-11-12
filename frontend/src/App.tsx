import { useCallback, useEffect, useMemo, useState } from 'react';
import { ApiClient } from './api/http';
import { ServersScreen } from './components/servers/ServersScreen';
import { Workspace } from './components/layout/Workspace';
import { Spinner } from './components/ui/primitives';
import {
  addServer,
  browserStore,
  loadSelectedServerId,
  needsToken,
  removeServer,
  saveSelectedServerId,
  updateServer,
  type ServerConfig,
  type ServerDraft,
} from './store/servers';
import { createServerRepo } from './store/serverRepo';
import { platformVault } from './store/platformVault';
import { clearTokenRejected } from './store/authState';

interface Connection {
  server: ServerConfig;
  version: string;
}

export function App() {
  const store = browserStore();
  const repo = useMemo(() => createServerRepo(store, platformVault()), [store]);
  const [servers, setServers] = useState<ServerConfig[]>([]);
  const [connection, setConnection] = useState<Connection | null>(null);
  const [restoring, setRestoring] = useState(true);
  const [storageWarning, setStorageWarning] = useState<string | null>(null);

  const persist = useCallback(
    (next: ServerConfig[], changed?: ServerConfig) => {
      setServers(next);
      void repo.persist(next, changed).then((ok) => {
        setStorageWarning(ok ? null : 'The token could not be saved securely; it is kept for this session only.');
      });
    },
    [repo],
  );

  // Load servers (migrating legacy tokens), then re-enter the last used server
  // if it is still reachable and its token is available.
  useEffect(() => {
    let cancelled = false;
    void (async () => {
      const loaded = await repo.loadAll();
      if (cancelled) return;
      setServers(loaded);
      const id = loadSelectedServerId(store);
      const server = id ? loaded.find((s) => s.id === id) : undefined;
      if (!server || needsToken(server)) {
        setRestoring(false);
        return;
      }
      try {
        const health = await new ApiClient(server).health();
        if (!cancelled) setConnection({ server, version: health.version });
      } catch {
        /* fall back to the server list */
      } finally {
        if (!cancelled) setRestoring(false);
      }
    })();
    return () => {
      cancelled = true;
    };
  }, []);

  const save = (next: ServerConfig[], id: string) => persist(next, next.find((s) => s.id === id));

  const connect = (server: ServerConfig, version: string) => {
    saveSelectedServerId(store, server.id);
    setConnection({ server, version });
  };

  // Saving a server (usually with a replacement token) clears a rejected-token
  // state so clients may try again; a daemon-side throttle stays in force.
  const update = (id: string, draft: ServerDraft): ServerConfig | undefined => {
    const next = updateServer(servers, id, draft);
    clearTokenRejected(id);
    save(next, id);
    return next.find((s) => s.id === id);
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
        onUpdateServer={(draft) => {
          const updated = update(connection.server.id, draft);
          if (updated) setConnection({ server: updated, version: connection.version });
        }}
      />
    );
  }

  return (
    <ServersScreen
      servers={servers}
      storageWarning={storageWarning}
      onAdd={(draft: ServerDraft) => {
        const next = addServer(servers, draft);
        save(next, next[next.length - 1]!.id);
      }}
      onUpdate={(id, draft) => void update(id, draft)}
      onDelete={(id) => {
        persist(removeServer(servers, id));
        void repo.forget(id);
      }}
      onConnect={connect}
    />
  );
}
