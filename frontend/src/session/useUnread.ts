import { useCallback, useEffect, useMemo, useState } from 'react';
import type { SessionRecord } from '../api/types';
import { browserStore } from '../store/servers';
import { isUnread, loadUnread, markSeen, markUnseen, pruneUnread, saveUnread } from '../store/unread';

export interface UnreadTracker {
  isUnread: (session: SessionRecord) => boolean;
  markRead: (session: SessionRecord) => void;
  markUnread: (session: SessionRecord) => void;
}

/** Unread dots for the sidebar, persisted per server. The open session is always read. */
export function useUnread(serverId: string, sessions: SessionRecord[], activeId: string | null, loaded: boolean): UnreadTracker {
  const store = useMemo(() => browserStore(), []);
  const [state, setState] = useState(() => loadUnread(store, serverId, new Date().toISOString()));

  useEffect(() => saveUnread(store, serverId, state), [store, serverId, state]);

  const active = sessions.find((s) => s.id === activeId);
  const activeUpdatedAt = active?.updated_at;
  useEffect(() => {
    if (!activeId || !activeUpdatedAt) return;
    setState((current) => markSeen(current, { id: activeId, updated_at: activeUpdatedAt }));
  }, [activeId, activeUpdatedAt]);

  useEffect(() => {
    if (!loaded || sessions.length === 0) return;
    const ids = new Set(sessions.map((s) => s.id));
    setState((current) => pruneUnread(current, ids));
  }, [loaded, sessions]);

  const check = useCallback((session: SessionRecord) => session.id !== activeId && isUnread(state, session), [state, activeId]);
  const markRead = useCallback((session: SessionRecord) => setState((current) => markSeen(current, session)), []);
  const markUnread = useCallback((session: SessionRecord) => setState((current) => markUnseen(current, session.id)), []);

  return { isUnread: check, markRead, markUnread };
}
