// Session controller hook: subscribes over WebSocket, hydrates from REST,
// replays events that raced the history fetch, and exposes user actions.

import { useCallback, useEffect, useRef, useState, useSyncExternalStore } from 'react';
import type { ApiClient } from '../api/http';
import type { PermissionDecision, ServerMessage } from '../api/types';
import type { MahcodeSocket } from '../api/ws';
import { newId } from '../lib/id';
import { nextQueued, type sessionReducer } from './reducer';
import { SessionStore } from './sessionStore';
import { childrenToReconcile, lookupChildren, reconcileEvents } from './reconcileChildren';

export interface SessionController {
  state: ReturnType<typeof sessionReducer>;
  store: SessionStore;
  loadError: string | null;
  /** Send (idle) or steer (running). Returns false when it could not be delivered. */
  send: (text: string, model: string | null) => boolean;
  cancel: () => void;
  answerQuestion: (answer: string) => void;
  answerPermission: (requestId: string, decision: PermissionDecision) => void;
  reload: () => void;
  /** Request context compaction (WS `compact`). Returns false when not delivered. */
  compact: (model: string | null) => boolean;
  /** Enable/disable the watchdog for this session (WS `set_watchdog_enabled`). */
  setWatchdogEnabled: (enabled: boolean) => boolean;
  /** Append a local system notice to the transcript. */
  notify: (text: string, tone?: 'info' | 'error') => void;
  /** Clear the visible transcript locally. */
  clear: () => void;
  /** Load an older page of messages when scrolling up. */
  loadOlderHistory: () => void;
  /** Trim older messages when returning to the bottom. */
  trimHistory: () => void;
  /** Remove a queued message by key without sending. */
  removeQueued: (key: string) => void;
  /** Steer the running turn with a queued message immediately. */
  steerQueued: (key: string) => void;
  /** True while an older-history page is currently being fetched. */
  loadingOlder: boolean;
}

const HISTORY_PAGE_SIZE = 20;

/**
 * Whether a `subscribed` or `watching` acknowledgement should trigger a
 * history reload (which also flushes and clears the reconnect event buffer).
 *
 * On reconnect, `MahcodeSocket` sends `watch` instead of `subscribe` when any
 * pane has called `socket.watch(sessionId)`, so the server replies with
 * `watching` rather than `subscribed`. Only reload on `watching` while
 * buffering so a normal post-mount debounced `watch` does not double-fetch.
 */
export function shouldReloadOnAck(
  message: ServerMessage,
  sessionId: string,
  buffering: boolean,
): boolean {
  if (message.kind === 'subscribed') return message.session_id === sessionId;
  if (message.kind === 'watching') return buffering && message.session_ids.includes(sessionId);
  return false;
}

export function useSession(api: ApiClient, socket: MahcodeSocket, sessionId: string): SessionController {
  const storeRef = useRef<SessionStore | null>(null);
  if (storeRef.current === null) {
    storeRef.current = new SessionStore(sessionId);
  }
  const store = storeRef.current;
  const dispatch = store.dispatch;
  const state = useSyncExternalStore(store.subscribeCoarse, store.getCoarseState, store.getCoarseState);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [loadingOlder, setLoadingOlder] = useState(false);
  /** Non-null while a (re)subscribe is in flight: messages are held until history lands. */
  const bufferRef = useRef<ServerMessage[] | null>([]);
  const generationRef = useRef(0);
  const loadingOlderRef = useRef(false);
  const modelRef = useRef<string | null>(null);
  /** Bumped after every (re)hydrate: triggers one child-status reconciliation. */
  const [hydrations, setHydrations] = useState(0);
  const deltaQueueRef = useRef<ServerMessage[]>([]);
  const deltaFrameRef = useRef<number | ReturnType<typeof setTimeout> | null>(null);

  const flushDeltas = useCallback(() => {
    if (deltaFrameRef.current !== null) {
      if (typeof cancelAnimationFrame === 'function') cancelAnimationFrame(deltaFrameRef.current as number);
      else clearTimeout(deltaFrameRef.current as ReturnType<typeof setTimeout>);
      deltaFrameRef.current = null;
    }
    const queued = deltaQueueRef.current;
    if (queued.length === 0) return;
    deltaQueueRef.current = [];
    const now = Date.now();
    for (const msg of queued) dispatch({ type: 'server', message: msg, now });
  }, []);

  const enqueueDelta = useCallback(
    (message: ServerMessage) => {
      if (message.kind !== 'event' || (message.type !== 'token_delta' && message.type !== 'thinking_delta')) return;
      const queue = deltaQueueRef.current;
      const last = queue[queue.length - 1];
      if (
        last &&
        last.kind === 'event' &&
        last.type === message.type &&
        last.session_id === message.session_id &&
        last.message_id === message.message_id
      ) {
        last.delta += message.delta;
      } else {
        queue.push({ ...message });
      }
      if (deltaFrameRef.current === null) {
        deltaFrameRef.current =
          typeof requestAnimationFrame === 'function'
            ? requestAnimationFrame(flushDeltas)
            : setTimeout(flushDeltas, 16);
      }
    },
    [flushDeltas],
  );

  const load = useCallback(() => {
    flushDeltas();
    const generation = ++generationRef.current;
    loadingOlderRef.current = false;
    setLoadingOlder(false);
    Promise.all([api.listMessagesPage(sessionId, HISTORY_PAGE_SIZE), api.getSession(sessionId).catch(() => null)])
      .then(([{ messages, hasMore }, session]) => {
        if (generation !== generationRef.current) return;
        setLoadError(null);
        dispatch({ type: 'hydrate', messages, session, now: Date.now(), hasMore });
        const buffered = bufferRef.current ?? [];
        bufferRef.current = null;
        for (const message of buffered) dispatch({ type: 'server', message, now: Date.now() });
        setHydrations((n) => n + 1);
      })
      .catch((error: Error) => {
        if (generation !== generationRef.current) return;
        bufferRef.current = null;
        setLoadError(error.message);
      });
  }, [api, sessionId]);

  useEffect(() => {
    dispatch({ type: 'reset', sessionId });
    setLoadError(null);
    bufferRef.current = [];
    const offMessage = socket.onMessage((message) => {
      if (message.kind === 'subscribed' || message.kind === 'watching') {
        if (shouldReloadOnAck(message, sessionId, bufferRef.current !== null)) load();
        return;
      }
      if (message.kind === 'pong') return;
      // Antigravity self-woke reply landed in the transcript: refresh history
      // for the current session the same way initial load does.
      if (
        message.kind === 'event' &&
        message.type === 'session_history_changed' &&
        message.session_id === sessionId
      ) {
        load();
        return;
      }
      if (bufferRef.current) {
        bufferRef.current.push(message);
      } else if (
        message.kind === 'event' &&
        (message.type === 'token_delta' || message.type === 'thinking_delta')
      ) {
        enqueueDelta(message);
      } else {
        flushDeltas();
        dispatch({ type: 'server', message, now: Date.now() });
      }
    });
    let first = true;
    const offState = socket.onState((connection) => {
      // The socket re-sends the subscription right after `open`; hold events
      // until the post-subscribe history fetch completes.
      if (connection === 'open' && !first) bufferRef.current = [];
      first = false;
    });
    socket.subscribe(sessionId);
    if (socket.connectionState !== 'open') load();
    return () => {
      generationRef.current += 1;
      flushDeltas();
      offMessage();
      offState();
    };
  }, [socket, sessionId, load, enqueueDelta, flushDeltas]);

  // After each (re)hydrate, re-read children still shown as running: their
  // completion events may have been missed while the socket was down.
  useEffect(() => {
    if (!hydrations) return;
    const ids = childrenToReconcile(store.getState());
    if (!ids.length) return;
    const generation = generationRef.current;
    void lookupChildren(ids, (id) => api.getSession(id)).then((results) => {
      if (generation !== generationRef.current) return;
      for (const message of reconcileEvents(results)) dispatch({ type: 'server', message, now: Date.now() });
    });
    // Only once per hydrate, against the state that hydrate produced.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [hydrations, api, store, dispatch]);

  const sendNow = useCallback(
    (text: string, model: string | null, messageId: string) =>
      socket.send({ command: 'send_message', session_id: sessionId, content: text, message_id: messageId, model }),
    [socket, sessionId],
  );

  const send = useCallback(
    (text: string, model: string | null) => {
      const current = store.getState();
      // Subagent child sessions are view-only; migrating or handing-off
      // sessions lock input.
      if (current.parentSessionId || current.migration || current.handoff) return false;
      modelRef.current = model;
      if (current.running) {
        const steerId = newId();
        if (!socket.send({ command: 'steer', session_id: sessionId, steer_id: steerId, content: text })) return false;
        dispatch({ type: 'local_steer', steerId, text });
        return true;
      }
      const messageId = newId();
      if (!sendNow(text, model, messageId)) return false;
      dispatch({ type: 'local_send', messageId, text, now: Date.now() });
      return true;
    },
    [socket, sessionId, store, dispatch, sendNow],
  );

  // Steers rejected because the turn already ended are re-sent as normal
  // messages once the session is idle, like the TUI's queued messages.
  const queued = nextQueued(state);
  useEffect(() => {
    if (!queued || !state.loaded) return;
    if (sendNow(queued.text, modelRef.current, queued.key)) {
      dispatch({ type: 'dequeue', key: queued.key, now: Date.now() });
    }
  }, [queued?.key, queued?.text, state.loaded, sendNow]);

  const cancel = useCallback(() => {
    socket.send({ command: 'cancel', session_id: sessionId });
    void api.cancelSession(sessionId).catch(() => undefined);
    dispatch({
      type: 'server',
      message: { kind: 'event', type: 'session_status_changed', session_id: sessionId, status: 'idle' },
      now: Date.now(),
    });
  }, [api, socket, sessionId]);

  const answerQuestion = useCallback(
    (answer: string) => {
      const question = store.getState().question;
      if (!question) return;
      const ok = socket.send({
        command: 'answer_question',
        session_id: sessionId,
        message_id: question.messageId,
        call_id: question.callId,
        answer,
      });
      if (ok) dispatch({ type: 'question_answered', now: Date.now() });
    },
    [socket, sessionId, store, dispatch],
  );

  const answerPermission = useCallback(
    (requestId: string, decision: PermissionDecision) => {
      const prompt = store.getState().permissions.find((p) => p.request_id === requestId);
      if (!prompt) return;
      const ok = socket.send({
        command: 'answer_permission',
        session_id: prompt.session_id,
        request_id: requestId,
        decision,
      });
      if (ok) dispatch({ type: 'permission_resolved', requestId });
    },
    [socket, store, dispatch],
  );

  const reload = useCallback(() => {
    bufferRef.current = [];
    if (socket.connectionState === 'open') socket.subscribe(sessionId);
    else load();
  }, [socket, sessionId, load]);

  const compact = useCallback(
    (model: string | null) => {
      if (!socket.send({ command: 'compact', session_id: sessionId, model })) return false;
      dispatch({ type: 'local_compact', now: Date.now() });
      return true;
    },
    [socket, sessionId],
  );

  const setWatchdogEnabled = useCallback(
    (enabled: boolean) => socket.send({ command: 'set_watchdog_enabled', session_id: sessionId, enabled }),
    [socket, sessionId],
  );

  const notify = useCallback((text: string, tone?: 'info' | 'error') => dispatch({ type: 'local_notice', text, tone }), []);
  const clear = useCallback(() => dispatch({ type: 'local_clear' }), []);

  const loadOlderHistory = useCallback(() => {
    const current = store.getState();
    if (loadingOlderRef.current || !current.hasMoreHistory || !current.oldestMessageId) return;
    const generation = generationRef.current;
    const before = current.oldestMessageId;
    loadingOlderRef.current = true;
    setLoadingOlder(true);
    api
      .listMessagesPage(sessionId, HISTORY_PAGE_SIZE, before)
      .then(({ messages, hasMore }) => {
        if (generation !== generationRef.current) return;
        dispatch({ type: 'prepend_history', messages, hasMore, now: Date.now() });
      })
      .catch((error: unknown) => {
        if (generation !== generationRef.current) return;
        // Stop auto-loading: an empty final page clears hasMoreHistory so the fill loop cannot retry.
        dispatch({ type: 'prepend_history', messages: [], hasMore: false, now: Date.now() });
        const reason = error instanceof Error ? error.message : String(error);
        dispatch({ type: 'local_notice', text: `Could not load earlier messages: ${reason}`, tone: 'error' });
      })
      .finally(() => {
        if (generation === generationRef.current) {
          loadingOlderRef.current = false;
          setLoadingOlder(false);
        }
      });
  }, [api, sessionId, store, dispatch]);

  const trimHistory = useCallback(() => {
    dispatch({ type: 'trim_history', keepLatest: HISTORY_PAGE_SIZE });
  }, []);

  const removeQueued = useCallback((key: string) => {
    dispatch({ type: 'remove_queued', key });
  }, []);

  const steerQueued = useCallback(
    (key: string) => {
      const item = store.getState().items.find((i) => i.kind === 'user' && i.key === key && i.delivery === 'queued');
      if (!item || item.kind !== 'user') return;
      dispatch({ type: 'remove_queued', key });
      send(item.text, modelRef.current);
    },
    [store, dispatch, send],
  );

  return {
    state,
    store,
    loadError,
    send,
    cancel,
    answerQuestion,
    answerPermission,
    reload,
    compact,
    setWatchdogEnabled,
    notify,
    clear,
    loadOlderHistory,
    trimHistory,
    removeQueued,
    steerQueued,
    loadingOlder,
  };
}
