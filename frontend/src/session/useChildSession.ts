// Read-only controller for a child session shown in the overlay: hydrates from
// REST, replays live events recorded before it opened (the child's transcript
// is persisted only when it finishes), then follows the parent socket's live
// stream. It never sends commands.
//
// Any session id works here: subagent children and sessions attached to the
// parent (`owner_session_id`) both stream through the parent's subscription.
// Attached sessions are opened with `poll: true` as a fallback that re-reads
// persisted history while one runs and no live events have arrived.

import { useCallback, useEffect, useReducer, useRef, useState } from 'react';
import type { ApiClient } from '../api/http';
import type { MessageRecord, ServerMessage, SessionRecord, SystemEvent } from '../api/types';
import type { MahcodeSocket } from '../api/ws';
import type { ChildEventLog } from './childEventLog';
import { sessionReducer } from './reducer';
import { initialSessionState, type ChildStatus, type SessionViewState } from './state';

export interface ChildSessionView {
  state: SessionViewState;
  record: SessionRecord | null;
  status: ChildStatus;
  loadError: string | null;
}

/** Replay recorded live events only while the persisted history is still just the task prompt. */
export function shouldReplayLog(messages: MessageRecord[], session: SessionRecord | null): boolean {
  return session?.status !== 'completed' && session?.status !== 'faulted' && !messages.some((m) => m.role === 'assistant');
}

export function childStatus(
  record: SessionRecord | null,
  finished: { success: boolean } | null,
  fallback: ChildStatus | undefined,
): ChildStatus {
  if (finished) return finished.success ? 'completed' : 'failed';
  switch (record?.status) {
    case 'running':
      return 'running';
    case 'faulted':
      return 'failed';
    case 'completed':
    case 'idle':
      return 'completed';
    default:
      return fallback ?? 'unknown';
  }
}

export function useChildSession(
  api: ApiClient,
  socket: MahcodeSocket,
  log: ChildEventLog | null,
  sessionId: string,
  fallbackStatus?: ChildStatus,
  /** Re-read history while the session runs (sessions with no live stream). */
  poll = false,
): ChildSessionView {
  const [state, dispatch] = useReducer(sessionReducer, sessionId, initialSessionState);
  const [record, setRecord] = useState<SessionRecord | null>(null);
  const [finished, setFinished] = useState<{ success: boolean } | null>(null);
  const [loadError, setLoadError] = useState<string | null>(null);
  const bufferRef = useRef<ServerMessage[] | null>([]);
  const generationRef = useRef(0);
  /** Live transcript events received for this session (0 → no stream). */
  const liveEventsRef = useRef(0);
  const runningRef = useRef(false);

  const load = useCallback(
    (replay: SystemEvent[], replaceOnlyWhenPersisted: boolean) => {
      const generation = ++generationRef.current;
      Promise.all([api.listMessages(sessionId), api.getSession(sessionId).catch(() => null)])
        .then(([messages, session]) => {
          if (generation !== generationRef.current) return;
          setLoadError(null);
          setRecord(session);
          const persisted = messages.some((m) => m.role === 'assistant');
          if (!replaceOnlyWhenPersisted || persisted) {
            dispatch({ type: 'hydrate', messages, session, now: Date.now() });
            if (shouldReplayLog(messages, session)) {
              for (const event of replay) dispatch({ type: 'event', event, now: Date.now() });
            }
          }
          const buffered = bufferRef.current ?? [];
          bufferRef.current = null;
          for (const message of buffered) dispatch({ type: 'server', message, now: Date.now() });
        })
        .catch((error: Error) => {
          if (generation !== generationRef.current) return;
          bufferRef.current = null;
          setLoadError(error.message);
        });
    },
    [api, sessionId],
  );

  useEffect(() => {
    dispatch({ type: 'reset', sessionId });
    setFinished(null);
    bufferRef.current = [];
    liveEventsRef.current = 0;
    // Snapshot before buffering starts so no event is applied twice.
    const replay = log?.eventsFor(sessionId) ?? [];
    let reloadTimer: ReturnType<typeof setTimeout> | null = null;
    const off = socket.onMessage((message) => {
      if (message.kind !== 'event') return;
      const event = message as SystemEvent;
      if (event.type !== 'session_status_changed' && 'session_id' in event && event.session_id === sessionId) {
        liveEventsRef.current += 1;
      }
      if (event.type === 'session_status_changed' && event.session_id === sessionId) {
        if (event.status === 'running') {
          setFinished(null);
          setRecord((prev) => (prev ? { ...prev, status: 'running' } : prev));
        } else if (event.status === 'completed' || event.status === 'faulted' || event.status === 'idle') {
          setRecord((prev) => (prev ? { ...prev, status: event.status } : prev));
        }
      }
      if (event.type === 'subagent_completed' && event.child_session_id === sessionId) {
        setFinished({ success: event.success });
        // The finished child's full transcript is now persisted: refresh from it.
        if (reloadTimer) clearTimeout(reloadTimer);
        reloadTimer = setTimeout(() => {
          bufferRef.current = bufferRef.current ?? [];
          load([], true);
        }, 250);
        return;
      }
      if (bufferRef.current) bufferRef.current.push(message);
      else dispatch({ type: 'server', message, now: Date.now() });
    });
    load(replay, false);
    // A session with no live stream (an attached one) is followed by re-reading
    // its persisted history while it runs, so the overlay keeps up.
    const timer = poll
      ? setInterval(() => {
          if (runningRef.current && liveEventsRef.current === 0) load([], false);
        }, 4000)
      : null;
    return () => {
      generationRef.current += 1;
      if (reloadTimer) clearTimeout(reloadTimer);
      if (timer !== null) clearInterval(timer);
      off();
    };
  }, [socket, sessionId, log, load, poll]);

  const status = childStatus(record, finished, fallbackStatus);
  useEffect(() => {
    runningRef.current = status === 'running';
  }, [status]);
  return { state, record, status, loadError };
}
