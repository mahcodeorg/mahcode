// MCP server statuses for a session. A plain `GET /api/sessions/{id}/mcp` is
// side-effect free (the daemon answers from its last discovery or from config
// parsing), so it loads on session switch and when the tab regains focus.
// Real discovery (`refresh=1`) connects to and spawns every enabled server —
// on macOS a stdio server may raise a privacy prompt — so it only runs when
// the user explicitly asks (Refresh / "Check now").

import { useCallback, useEffect, useRef, useState } from 'react';
import type { ApiClient } from '../api/http';
import type { McpServerStatus } from '../api/types';

const cache = new Map<string, McpServerStatus[]>();

export interface SessionMcp {
  data: McpServerStatus[] | null;
  loading: boolean;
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
  const [error, setError] = useState<string | null>(null);
  const token = useRef(0);

  const load = useCallback(
    (refresh: boolean) => {
      const id = ++token.current;
      setLoading(true);
      setError(null);
      api
        .listSessionMcp(sessionId, refresh)
        .then((next) => {
          cache.set(key, next);
          if (id === token.current) setData(next);
        })
        .catch((e: Error) => {
          if (id === token.current) setError(e.message);
        })
        .finally(() => {
          if (id === token.current) setLoading(false);
        });
    },
    [api, sessionId, key],
  );
  const reload = useCallback(() => load(false), [load]);
  const refresh = useCallback(() => load(true), [load]);

  useEffect(() => {
    if (!enabled) return;
    setData(cache.get(key) ?? null);
    reload();
    const onVisible = () => {
      if (document.visibilityState === 'visible') reload();
    };
    document.addEventListener('visibilitychange', onVisible);
    return () => {
      document.removeEventListener('visibilitychange', onVisible);
      token.current++;
    };
  }, [key, enabled, reload]);

  return { data, loading, error, reload, refresh };
}
