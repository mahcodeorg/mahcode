// Projects, sessions, and models for the connected daemon, kept fresh by
// the global session-meta events the WebSocket forwards to every client.

import { useCallback, useEffect, useRef, useState } from 'react';
import type { ApiClient } from '../api/http';
import type { ModelInfo, ProjectRecord, SessionRecord } from '../api/types';
import type { MahcodeSocket } from '../api/ws';

export interface WorkspaceData {
  projects: ProjectRecord[];
  sessions: SessionRecord[];
  models: ModelInfo[];
  loading: boolean;
  error: string | null;
  refresh: () => void;
  upsertSession: (session: SessionRecord) => void;
  removeSession: (id: string) => void;
}

export function useWorkspaceData(api: ApiClient, socket: MahcodeSocket): WorkspaceData {
  const [projects, setProjects] = useState<ProjectRecord[]>([]);
  const [sessions, setSessions] = useState<SessionRecord[]>([]);
  const [models, setModels] = useState<ModelInfo[]>([]);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const refreshTimer = useRef<ReturnType<typeof setTimeout> | null>(null);

  const refresh = useCallback(() => {
    Promise.all([api.listProjects(), api.listSessions()])
      .then(([p, s]) => {
        setProjects(p);
        setSessions(s);
        setError(null);
      })
      .catch((e: Error) => setError(e.message))
      .finally(() => setLoading(false));
  }, [api]);

  useEffect(() => {
    refresh();
    api
      .listModels()
      .then(setModels)
      .catch(() => setModels([]));
  }, [api, refresh]);

  useEffect(() => {
    const scheduleRefresh = () => {
      if (refreshTimer.current) clearTimeout(refreshTimer.current);
      refreshTimer.current = setTimeout(refresh, 400);
    };
    const offMessage = socket.onMessage((message) => {
      if (message.kind !== 'event') return;
      const now = new Date().toISOString();
      if (message.type === 'session_created') scheduleRefresh();
      else if (message.type === 'session_renamed') {
        const { session_id, title } = message;
        setSessions((list) => list.map((s) => (s.id === session_id ? { ...s, title } : s)));
      } else if (message.type === 'session_status_changed') {
        const { session_id, status } = message;
        setSessions((list) => {
          if (!list.some((s) => s.id === session_id)) {
            scheduleRefresh();
            return list;
          }
          return list.map((s) => (s.id === session_id ? { ...s, status, updated_at: now, status_changed_at: now } : s));
        });
      }
    });
    // Catch up on anything missed while disconnected.
    let first = true;
    const offState = socket.onState((state) => {
      if (state === 'open' && !first) refresh();
      first = false;
    });
    return () => {
      offMessage();
      offState();
      if (refreshTimer.current) clearTimeout(refreshTimer.current);
    };
  }, [socket, refresh]);

  const upsertSession = useCallback((session: SessionRecord) => {
    setSessions((list) => [session, ...list.filter((s) => s.id !== session.id)]);
  }, []);

  const removeSession = useCallback((id: string) => {
    setSessions((list) => list.filter((s) => s.id !== id));
  }, []);

  return { projects, sessions, models, loading, error, refresh, upsertSession, removeSession };
}
