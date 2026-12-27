// Projects, sessions, and models for the connected daemon, kept fresh by
// the global session-meta events the WebSocket forwards to every client.

import { useCallback, useEffect, useRef, useState } from 'react';
import type { ApiClient } from '../api/http';
import type { ModelInfo, ProjectRecord, SessionRecord, SystemEvent } from '../api/types';
import type { MahcodeSocket } from '../api/ws';
import { MODELS_CHANGED_EVENT } from './useEngineStatus';
import { applySessionListEvent, LIST_EVENTS } from './sessionListEvents';


export interface WorkspaceData {
  projects: ProjectRecord[];
  sessions: SessionRecord[];
  models: ModelInfo[];
  loading: boolean;
  error: string | null;
  refresh: () => void;
  upsertSession: (session: SessionRecord) => void;
  removeSession: (id: string) => void;
  /** Merge fields into a cached session without reordering the list. */
  patchSession: (id: string, fields: Partial<SessionRecord>) => void;
  /** Merge fields into cached projects (optimistic sidebar reorder/nesting). */
  patchProjects: (changes: readonly { id: string; fields: Partial<ProjectRecord> }[]) => void;
}

interface CachedLists {
  projects: ProjectRecord[];
  sessions: SessionRecord[];
  models: ModelInfo[];
}

/**
 * Last lists seen per server (memory only, never persisted), so switching back
 * to a server paints its sidebar instantly while a refresh runs.
 */
const listCache = new Map<string, CachedLists>();

/** Tests: forget cached lists. */
export function clearWorkspaceCache(): void {
  listCache.clear();
}

export function useWorkspaceData(api: ApiClient, socket: MahcodeSocket, cacheKey?: string): WorkspaceData {
  const [cached] = useState(() => (cacheKey ? listCache.get(cacheKey) : undefined));
  const [projects, setProjects] = useState<ProjectRecord[]>(cached?.projects ?? []);
  const [sessions, setSessions] = useState<SessionRecord[]>(cached?.sessions ?? []);
  const [models, setModels] = useState<ModelInfo[]>(cached?.models ?? []);
  const [loading, setLoading] = useState(!cached);
  const [error, setError] = useState<string | null>(null);
  const refreshTimer = useRef<ReturnType<typeof setTimeout> | null>(null);

  const refreshModels = useCallback(() => {
    api
      .listModels()
      .then(setModels)
      .catch(() => undefined);
  }, [api]);

  const fetchSeq = useRef(0);
  // Bumped by local read-state changes, which an in-flight list predates.
  const readEpoch = useRef(0);

  const refresh = useCallback(function load() {
    const seq = ++fetchSeq.current;
    const epoch = readEpoch.current;
    Promise.all([api.listProjects(), api.listSessions()])
      .then(([p, s]) => {
        if (seq !== fetchSeq.current) return;
        if (epoch !== readEpoch.current) return load();
        setProjects(p);
        setSessions(s);
        setError(null);
      })
      .catch((e: Error) => setError(e.message))
      .finally(() => setLoading(false));
    refreshModels();
  }, [api, refreshModels]);

  useEffect(() => {
    refresh();
  }, [refresh]);

  useEffect(() => {
    const onVisibility = () => {
      if (document.visibilityState === 'visible') {
        refresh();
      }
    };
    const interval = setInterval(refreshModels, 30_000);
    document.addEventListener('visibilitychange', onVisibility);
    window.addEventListener(MODELS_CHANGED_EVENT, refreshModels);
    return () => {
      window.removeEventListener(MODELS_CHANGED_EVENT, refreshModels);
      clearInterval(interval);
      document.removeEventListener('visibilitychange', onVisibility);
    };
  }, [refresh, refreshModels]);

  useEffect(() => {
    const scheduleRefresh = () => {
      if (refreshTimer.current) clearTimeout(refreshTimer.current);
      refreshTimer.current = setTimeout(refresh, 400);
    };
    const offMessage = socket.onMessage((message) => {
      if (message.kind !== 'event' || !LIST_EVENTS.has(message.type)) return;
      const now = new Date().toISOString();
      setSessions((list) => {
        const update = applySessionListEvent(list, message as SystemEvent, now);
        // Debounced, so a repeated updater invocation is harmless.
        if (update.refresh) scheduleRefresh();
        return update.sessions;
      });
    });
    // Catch up on anything missed while disconnected.
    let first = true;
    const offState = socket.onState((state) => {
      if (state === 'open') {
        if (!first) refresh();
        else refreshModels();
      }
      first = false;
    });
    return () => {
      offMessage();
      offState();
      if (refreshTimer.current) clearTimeout(refreshTimer.current);
    };
  }, [socket, refresh]);

  useEffect(() => {
    if (cacheKey && !loading) listCache.set(cacheKey, { projects, sessions, models });
  }, [cacheKey, loading, projects, sessions, models]);

  const upsertSession = useCallback((session: SessionRecord) => {
    setSessions((list) => [session, ...list.filter((s) => s.id !== session.id)]);
  }, []);

  const removeSession = useCallback((id: string) => {
    setSessions((list) => list.filter((s) => s.id !== id));
  }, []);

  const patchSession = useCallback((id: string, fields: Partial<SessionRecord>) => {
    if (fields.unread !== undefined) readEpoch.current += 1;
    setSessions((list) => list.map((s) => (s.id === id ? { ...s, ...fields } : s)));
  }, []);

  const patchProjects = useCallback((changes: readonly { id: string; fields: Partial<ProjectRecord> }[]) => {
    setProjects((list) =>
      list.map((p) => {
        const change = changes.find((c) => c.id === p.id);
        return change ? { ...p, ...change.fields } : p;
      }),
    );
  }, []);

  return { projects, sessions, models, loading, error, refresh, upsertSession, removeSession, patchSession, patchProjects };
}
