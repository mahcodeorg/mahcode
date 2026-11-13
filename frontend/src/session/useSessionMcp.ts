// MCP server statuses for a session. `GET /api/sessions/{id}/mcp` makes the
// daemon connect to every enabled server (it spawns stdio servers), so this
// never polls on a timer: it loads on session switch, on explicit refresh,
// and when the tab regains focus after the cached result went stale.

import { useCallback, useEffect, useRef, useState } from 'react';
import type { ApiClient } from '../api/http';
import type { McpServerStatus } from '../api/types';

const STALE_MS = 5 * 60_000;

interface Entry {
  data: McpServerStatus[];
  at: number;
}

const cache = new Map<string, Entry>();

export interface SessionMcp {
  data: McpServerStatus[] | null;
  loading: boolean;
  error: string | null;
  refresh: () => void;
}

export function useSessionMcp(api: ApiClient, serverId: string, sessionId: string, enabled = true): SessionMcp {
  const key = `${serverId}|${sessionId}`;
  const [data, setData] = useState<McpServerStatus[] | null>(() => cache.get(key)?.data ?? null);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const token = useRef(0);

  const load = useCallback(() => {
    const id = ++token.current;
    setLoading(true);
    setError(null);
    api
      .listSessionMcp(sessionId)
      .then((next) => {
        cache.set(key, { data: next, at: Date.now() });
        if (id === token.current) setData(next);
      })
      .catch((e: Error) => {
        if (id === token.current) setError(e.message);
      })
      .finally(() => {
        if (id === token.current) setLoading(false);
      });
  }, [api, sessionId, key]);

  useEffect(() => {
    if (!enabled) return;
    const cached = cache.get(key);
    setData(cached?.data ?? null);
    if (!cached || Date.now() - cached.at > STALE_MS) load();
    const onVisible = () => {
      const entry = cache.get(key);
      if (document.visibilityState === 'visible' && (!entry || Date.now() - entry.at > STALE_MS)) load();
    };
    document.addEventListener('visibilitychange', onVisible);
    return () => {
      document.removeEventListener('visibilitychange', onVisible);
      token.current++;
    };
  }, [key, enabled, load]);

  return { data, loading, error, refresh: load };
}
