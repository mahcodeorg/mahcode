import { Suspense, lazy, useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { apiClientFor, releaseTransport } from './api/transportFor';
import { Workspace } from './components/layout/Workspace';
import { Spinner } from './components/ui/primitives';

const FirstRunScreen = lazy(() => import('./components/servers/FirstRunScreen').then((m) => ({ default: m.FirstRunScreen })));
const PairScreen = lazy(() => import('./components/servers/PairScreen').then((m) => ({ default: m.PairScreen })));
const ServersScreen = lazy(() => import('./components/servers/ServersScreen').then((m) => ({ default: m.ServersScreen })));
import {
  addServer,
  browserStore,
  loadSelectedServerId,
  needsToken,
  removeServer,
  saveSelectedServerId,
  updateServer,
  upsertRelayServer,
  type ServerConfig,
  type ServerDraft,
} from './store/servers';
import { createServerRepo } from './store/serverRepo';
import { platformVault } from './store/platformVault';
import { clearTokenRejected, getAuthState } from './store/authState';
import { usePairingDeepLinks } from './lib/deepLinks';
import { pushController, usePush } from './push';
import { dropOpenSession, requestOpenSession, serverForMachine, type PushTarget } from './push/tap';
import { sessionIsGone } from './push/sessionCheck';
import type { PairingResult } from './relay/pairing';
import { useLocalDaemon } from './hooks/useLocalDaemon';
import { deviceKind, localServerName } from './lib/localDaemon';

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
  /** The saved server list has been read (possibly before the last server answers). */
  const [loaded, setLoaded] = useState(false);
  /** No server was saved at launch: look for the local one. */
  const [looking, setLooking] = useState(false);
  /** First launch, but the person asked for the server list. */
  const [showServers, setShowServers] = useState(false);
  const [storageWarning, setStorageWarning] = useState<string | null>(null);
  /** Pairing screen: `''` = blank, a link = pre-filled (deep link). */
  const [pairing, setPairing] = useState<string | null>(null);
  usePairingDeepLinks(setPairing);
  /** Last daemon version seen per server, so a tab switch needs no health round trip. */
  const versions = useRef(new Map<string, string>());
  /** Counts taps and server choices: a tap still being checked gives way to a later one. */
  const latestTap = useRef(0);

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
  // if it is still reachable and its token is available. With no server saved,
  // the local one is looked for (see `useLocalDaemon` below).
  useEffect(() => {
    let cancelled = false;
    void (async () => {
      const stored = await repo.loadAll();
      if (cancelled) return;
      setServers(stored);
      setLoaded(true);
      const id = loadSelectedServerId(store);
      const server = id ? stored.find((s) => s.id === id) : undefined;
      if (!server || needsToken(server)) {
        setLooking(stored.length === 0);
        setRestoring(false);
        return;
      }
      try {
        const health = await apiClientFor(server).health();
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

  // First launch: no server saved. Stops once one is added by any route.
  const searching = looking && servers.length === 0 && !connection;
  const probe = useLocalDaemon(searching, ({ baseUrl, version }) => {
    const next = addServer([], { name: localServerName(baseUrl), baseUrl });
    const local = next[0]!;
    versions.current.set(local.id, version);
    saveSelectedServerId(store, local.id);
    setServers(next);
    void repo.persist(next, local);
    setConnection({ server: local, version });
  });

  const save = (next: ServerConfig[], id: string) => persist(next, next.find((s) => s.id === id));

  const connect = (server: ServerConfig, version: string) => {
    versions.current.set(server.id, version);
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

  // The hash names a session on the server being left; the next server
  // restores its own last session (see store/lastSession.ts).
  const clearHash = () => {
    try {
      window.history.replaceState(null, '', '#/');
    } catch {
      /* sandboxed contexts may block history access */
    }
  };

  const disconnect = () => {
    if (connection) releaseTransport(connection.server.id);
    saveSelectedServerId(store, null);
    setConnection(null);
    clearHash();
  };

  // The person picking a server ends the wait of an earlier tapped notification.
  const leaveTap = () => {
    latestTap.current += 1;
    dropOpenSession();
  };

  // Tab switch: swap the workspace at once (it shows cached lists and restores
  // the server's last session) and learn the daemon version in the background.
  // A server that cannot be used without input (token not remembered, pairing
  // missing or revoked) opens the server list, which prompts for it.
  const switchServer = (target: ServerConfig) => {
    if (connection?.server.id === target.id) return;
    const relayRevoked = target.kind === 'relay' && getAuthState(target.id).kind === 'token_rejected';
    if (needsToken(target) || relayRevoked) {
      disconnect();
      return;
    }
    if (connection) releaseTransport(connection.server.id);
    clearHash();
    saveSelectedServerId(store, target.id);
    setConnection({ server: target, version: versions.current.get(target.id) ?? '' });
    apiClientFor(target)
      .health()
      .then(({ version }) => {
        versions.current.set(target.id, version);
        setConnection((current) => (current?.server.id === target.id ? { ...current, version } : current));
      })
      .catch(() => {
        /* the workspace surfaces connection and auth errors itself */
      });
  };

  // Host header menu: forget a server; leaving the active one returns to the list.
  const removeHost = (id: string) => {
    if (connection?.server.id === id) disconnect();
    else releaseTransport(id);
    forgetServer(id);
  };

  const forgetServer = (id: string) => {
    const server = servers.find((s) => s.id === id);
    persist(removeServer(servers, id));
    if (server) void pushController()?.forget(server);
    void repo.forget(id);
  };

  const addAndSwitch = (draft: ServerDraft) => {
    leaveTap();
    const next = addServer(servers, draft);
    const added = next[next.length - 1]!;
    save(next, added.id);
    switchServer(added);
  };

  // A successful pairing adds (or replaces) "<name> (via relay)" and selects it.
  const onPaired = async ({ machineName, relay, secrets }: PairingResult) => {
    const { servers: next, server } = upsertRelayServer(servers, { name: `${machineName} (via relay)`, relay, secrets });
    clearTokenRejected(server.id);
    releaseTransport(server.id);
    persist(next, server);
    try {
      const health = await apiClientFor(server).health();
      if (connection && connection.server.id !== server.id) releaseTransport(connection.server.id);
      connect(server, health.version);
    } catch {
      /* stays in the server list; the row shows the error on the next tap */
    }
  };

  // A tapped notification: show that session on the server it came from. An
  // unknown machine or session leaves the app as it is. The workspace remembers
  // the session only once it has found it.
  const latestSwitch = useRef(switchServer);
  latestSwitch.current = switchServer;
  const connectedId = useRef<string | undefined>(undefined);
  connectedId.current = connection?.server.id;
  const openFromPush = useRef<(target: PushTarget) => Promise<void>>(async () => undefined);
  openFromPush.current = async ({ sessionId, machineId }) => {
    const target = serverForMachine(servers, machineId, pushController()?.machineIds());
    if (!target) return;
    const tap = ++latestTap.current;
    const elsewhere = connectedId.current !== target.id;
    if (elsewhere && !needsToken(target) && (await sessionIsGone(target, sessionId))) return;
    if (tap !== latestTap.current) return;
    setPairing(null);
    requestOpenSession(target.id, sessionId);
    if (connectedId.current !== target.id) latestSwitch.current(target);
  };
  const onPushTap = useCallback((target: PushTarget) => void openFromPush.current(target), []);
  usePush(servers, loaded && !restoring, onPushTap);

  const pairScreen =
    pairing !== null ? (
      <Suspense fallback={null}>
        <PairScreen key={pairing} initialLink={pairing || undefined} onPaired={onPaired} onClose={() => setPairing(null)} />
      </Suspense>
    ) : null;

  if (restoring || (searching && !probe)) {
    return (
      <div className="app-shell flex items-center justify-center text-muted">
        <Spinner className="h-5 w-5" />
      </div>
    );
  }

  if (connection) {
    return (
      <>
        <Workspace
          key={connection.server.id}
          server={connection.server}
          version={connection.version}
          onSwitchServer={() => {
            leaveTap();
            disconnect();
          }}
          onUpdateServer={(draft) => {
            const updated = update(connection.server.id, draft);
            if (updated) setConnection({ server: updated, version: connection.version });
          }}
          onPair={() => setPairing('')}
          servers={servers}
          onSelectServer={(id) => {
            const target = servers.find((s) => s.id === id);
            if (!target) return;
            leaveTap();
            switchServer(target);
          }}
          onAddServer={addAndSwitch}
          onRemoveServer={removeHost}
        />
        {pairScreen}
      </>
    );
  }

  if (searching && probe && probe.kind !== 'ok' && !showServers) {
    return (
      <>
        <Suspense fallback={null}>
          <FirstRunScreen
            probe={probe}
            device={deviceKind()}
            onOtherComputer={() => setShowServers(true)}
            onPair={() => setPairing('')}
            onAddWithToken={addAndSwitch}
          />
        </Suspense>
        {pairScreen}
      </>
    );
  }

  return (
    <>
      <Suspense
        fallback={
          <div className="app-shell flex items-center justify-center text-muted">
            <Spinner className="h-5 w-5" />
          </div>
        }
      >
        <ServersScreen
          servers={servers}
          storageWarning={storageWarning}
          onAdd={(draft: ServerDraft) => {
            const next = addServer(servers, draft);
            save(next, next[next.length - 1]!.id);
          }}
          onUpdate={(id, draft) => void update(id, draft)}
          onDelete={(id) => {
            releaseTransport(id);
            forgetServer(id);
          }}
          onConnect={connect}
          onPair={() => setPairing('')}
          onBack={searching ? () => setShowServers(false) : undefined}
        />
      </Suspense>
      {pairScreen}
    </>
  );
}
