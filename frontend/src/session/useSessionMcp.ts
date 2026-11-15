// MCP server statuses for a session.
//
// - A plain `GET /api/sessions/{id}/mcp` is side-effect free (the daemon
//   answers from its last discovery or from config parsing), so it runs first
//   on session switch and whenever the tab regains focus.
// - Opening a session then asks with `auto=1`: the daemon runs one live
//   discovery only when it has no cached result for the workspace (or it is
//   older than 10 minutes) and otherwise answers from its cache, so the list
//   fills in by itself without respawning servers on every open.
// - Refresh / "Check now" sends `refresh=1` (live discovery, rate-limited
//   daemon-side to once per 10 s).

import { useCallback, useEffect, useRef, useState } from 'react';
import type { ApiClient, McpReadMode } from '../api/http';
import type { McpServerStatus } from '../api/types';

const cache = new Map<string, McpServerStatus[]>();

export interface SessionMcp {
  data: McpServerStatus[] | null;
  loading: boolean;
  /** A live check (auto on open, or Refresh) is in flight. */
  checking?: boolean;
  error: string | null;
  /** Re-read the daemon's cached statuses (never starts a server). */
  reload: () => void;
  /** Run real discovery: connects to and spawns every enabled server. */
  refresh: () => void;
}

export function useSessionMcp(api: ApiClient, serverId: string, sessionId: string, enabled = true): SessionMcp {
  const key = `${serverId}|${sessionId}`;
  const [data, setData] = useState<McpServerStatus[] | null>(() => cache.get(key) ?? null);
  const [loading, setLoading] = useState(false);
  const [checking, setChecking] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const token = useRef(0);

  const load = useCallback(
    (mode: McpReadMode, then?: McpReadMode) => {
      const id = ++token.current;
      const live = mode !== 'cached';
      setLoading(true);
      setChecking(live);
      setError(null);
      api
        .listSessionMcp(sessionId, mode)
        .then((next) => {
          cache.set(key, next);
          if (id === token.current) setData(next);
        })
        .catch((e: Error) => {
          if (id === token.current) setError(e.message);
        })
        .finally(() => {
          if (id !== token.current) return;
          if (then) {
            load(then);
          } else {
            setLoading(false);
            setChecking(false);
          }
        });
    },
    [api, sessionId, key],
  );
  const reload = useCallback(() => load('cached'), [load]);
  const refresh = useCallback(() => load('refresh'), [load]);

  useEffect(() => {
    if (!enabled) return;
    setData(cache.get(key) ?? null);
    load('cached', 'auto');
    const onVisible = () => {
      if (document.visibilityState === 'visible') reload();
    };
    document.addEventListener('visibilitychange', onVisible);
    return () => {
      document.removeEventListener('visibilitychange', onVisible);
      token.current++;
    };
  }, [key, enabled, load, reload]);

  return { data, loading, checking, error, reload, refresh };
}
