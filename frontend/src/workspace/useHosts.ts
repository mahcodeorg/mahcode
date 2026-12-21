// Host registry: one lazily created light connection per configured server
// other than the active one (the active one keeps the full Workspace shell).
// Direct hosts connect in the background; relay hosts connect on demand
// ("Connect"), because every relay tunnel is a separate Noise-over-WebSocket
// channel and most users have it closed until needed.

import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { apiClientFor, transportFor } from '../api/transportFor';
import { MahcodeSocket } from '../api/ws';
import { getHost } from '../api/workspacesHttp';
import type { ApiClient } from '../api/http';
import type { HostInfo } from '../api/workspaces';
import { getAuthState } from '../store/authState';
import type { HostSnapshot } from '../store/hosts';
import { needsToken, type ServerConfig } from '../store/servers';
import { HostConnection, type HostConnectionDeps } from './hostConnection';

/** Background sockets back off further than the active one (default 15 s). */
export const BACKGROUND_MAX_BACKOFF_MS = 60_000;

export const defaultHostDeps: HostConnectionDeps = {
  createApi: apiClientFor,
  createSocket: (server) =>
    new MahcodeSocket(server.baseUrl, server.token, {
      serverId: server.id,
      transport: transportFor(server),
      maxBackoffMs: BACKGROUND_MAX_BACKOFF_MS,
    }),
};

/** Whether a host should be connected in the background without asking. */
export function autoConnects(server: ServerConfig): boolean {
  return server.kind !== 'relay' && !needsToken(server) && getAuthState(server.id).kind === 'ok';
}

export interface Hosts {
  snapshots: Record<string, HostSnapshot | undefined>;
  activeInfo: HostInfo | null;
  /** Connect an on-demand (relay) host, or retry a failed one. */
  connect: (id: string) => void;
  reconnect: (id: string) => void;
}

export function useHosts(
  servers: readonly ServerConfig[],
  activeId: string,
  activeApi: ApiClient,
  deps: HostConnectionDeps = defaultHostDeps,
): Hosts {
  const [snapshots, setSnapshots] = useState<Record<string, HostSnapshot | undefined>>({});
  const [activeInfo, setActiveInfo] = useState<HostInfo | null>(null);
  const [manual, setManual] = useState<ReadonlySet<string>>(new Set());
  const connections = useRef(new Map<string, HostConnection>());
  const serversRef = useRef(servers);
  serversRef.current = servers;

  const onChange = useCallback(
    (id: string, snapshot: HostSnapshot) => setSnapshots((current) => ({ ...current, [id]: snapshot })),
    [],
  );

  // The active daemon's own description (label rule needs `is_local_request`).
  useEffect(() => {
    let cancelled = false;
    setActiveInfo(null);
    getHost(activeApi.workspaceClient())
      .then((info) => !cancelled && setActiveInfo(info))
      .catch(() => undefined);
    return () => {
      cancelled = true;
    };
  }, [activeApi, activeId]);

  const wantedKey = servers
    .filter((s) => s.id !== activeId && (autoConnects(s) || (manual.has(s.id) && !needsToken(s))))
    .map((s) => s.id)
    .join(',');

  useEffect(() => {
    const wanted = new Set(wantedKey ? wantedKey.split(',') : []);
    for (const [id, connection] of connections.current) {
      const config = serversRef.current.find((s) => s.id === id);
      // Gone, now active, or re-saved with different credentials: drop it.
      if (!wanted.has(id) || config !== connection.server) {
        connection.stop();
        connections.current.delete(id);
        setSnapshots(({ [id]: _dropped, ...rest }) => rest);
      }
    }
    for (const id of wanted) {
      const config = serversRef.current.find((s) => s.id === id);
      if (!config || connections.current.has(id)) continue;
      const connection = new HostConnection(config, deps, onChange);
      connections.current.set(id, connection);
      connection.start();
    }
  }, [wantedKey, servers, deps, onChange]);

  useEffect(() => {
    const map = connections.current;
    return () => {
      for (const connection of map.values()) connection.stop();
      map.clear();
    };
  }, []);

  const reconnect = useCallback((id: string) => connections.current.get(id)?.reconnect(), []);
  const connect = useCallback(
    (id: string) => {
      setManual((current) => new Set(current).add(id));
      reconnect(id);
    },
    [reconnect],
  );

  return useMemo(() => ({ snapshots, activeInfo, connect, reconnect }), [snapshots, activeInfo, connect, reconnect]);
}
