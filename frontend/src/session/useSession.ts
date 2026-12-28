// Session controller hook: binds the live sync (`sessionSync.ts`) to React and
// exposes user actions.

import { useCallback, useEffect, useRef, useState, useSyncExternalStore } from 'react';
import type { ApiClient } from '../api/http';
import type { PermissionDecision } from '../api/types';
import type { MahcodeSocket } from '../api/ws';
import { newId } from '../lib/id';
import { nextQueued, type sessionReducer } from './reducer';
import { SessionStore } from './sessionStore';
import { HISTORY_PAGE_SIZE, OLDER_PAGE_SIZE, startSessionSync, type SessionSync } from './sessionSync';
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
  /** Interrupt the running work to deliver a waiting message. */
  forceSend: (messageId: string) => boolean;
  /** Take back a message that waits for a compaction. */
  removeWaiting: (messageId: string) => boolean;
  /** True while an older-history page is currently being fetched. */
  loadingOlder: boolean;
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
  /** Bumped when the open session changes: drops replies meant for another one. */
  const generationRef = useRef(0);
  const syncRef = useRef<SessionSync | null>(null);
  const loadingOlderRef = useRef(false);
  const modelRef = useRef<string | null>(null);
  /** Bumped after every (re)hydrate: triggers one child-status reconciliation. */
  const [hydrations, setHydrations] = useState(0);

  useEffect(() => {
    dispatch({ type: 'reset', sessionId });
    modelRef.current = null;
    setLoadError(null);
    loadingOlderRef.current = false;
    setLoadingOlder(false);
    const sync = startSessionSync({
      api,
      socket,
      sessionId,
      store,
      onError: setLoadError,
      onHydrated: () => setHydrations((n) => n + 1),
    });
    syncRef.current = sync;
    return () => {
      generationRef.current += 1;
      syncRef.current = null;
      sync.dispose();
    };
  }, [api, socket, sessionId, store, dispatch]);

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
      // Subagent child sessions are view-only; handing-off sessions lock input.
      if (current.parentSessionId || current.handoff) return false;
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
    const sent = socket.send({ command: 'cancel', session_id: sessionId });
    // During a compaction Stop cancels only that, over the socket. The HTTP
    // stop would also drop the messages waiting for it.
    const { compacting } = store.getState();
    if (!(sent && compacting)) void api.cancelSession(sessionId).catch(() => undefined);
    dispatch({
      type: 'server',
      message: { kind: 'event', type: 'session_status_changed', session_id: sessionId, status: 'idle' },
      now: Date.now(),
    });
  }, [api, socket, sessionId, store]);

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

  const forceSend = useCallback(
    (messageId: string) => socket.send({ command: 'force_steer', session_id: sessionId, steer_id: messageId }),
    [socket, sessionId],
  );

  const removeWaiting = useCallback(
    (messageId: string) => socket.send({ command: 'remove_waiting', session_id: sessionId, message_id: messageId }),
    [socket, sessionId],
  );

  const reload = useCallback(() => syncRef.current?.resync(), []);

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
      .listMessagesPage(sessionId, OLDER_PAGE_SIZE, before)
      .then(({ messages, hasMore }) => {
        if (generation !== generationRef.current || store.getState().oldestMessageId !== before) return;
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
      if (send(item.text, modelRef.current)) {
        dispatch({ type: 'remove_queued', key });
      }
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
    forceSend,
    removeWaiting,
    loadingOlder,
  };
}
