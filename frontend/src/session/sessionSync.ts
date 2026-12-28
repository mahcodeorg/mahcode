// Keeps one open session in step with the daemon: subscribes, fetches history,
// holds events that race the fetch, and catches up after a reconnect, an app
// resume or a failed fetch (bounded retry, no polling).

import type { ApiClient } from '../api/http';
import { ApiError } from '../api/errors';
import type { MessageRecord, ServerMessage } from '../api/types';
import type { MahcodeSocket } from '../api/ws';
import { reachesLoaded } from './resync';
import type { SessionStore } from './sessionStore';

export const HISTORY_PAGE_SIZE = 20;
/** Scrolling up asks for more at a time, so a fast reader does not outrun the daemon. */
export const OLDER_PAGE_SIZE = 60;
/** How long to wait for a subscribe acknowledgement before fetching anyway. */
export const ACK_TIMEOUT_MS = 4_000;
export const RETRY_DELAYS_MS = [1_000, 2_000, 4_000, 8_000, 15_000, 30_000];
/** Older pages fetched at most to close the gap after a long absence. */
const MAX_CATCH_UP_PAGES = 5;
/** `visibilitychange`, `pageshow` and `online` often fire together. */
const RESUME_COALESCE_MS = 1_000;

/**
 * Whether a `subscribed` or `watching` acknowledgement should trigger a
 * history reload (which also flushes and clears the event buffer).
 *
 * `MahcodeSocket` sends `watch` instead of `subscribe` when panes are watched,
 * so the server replies with `watching`. Only reload on `watching` while
 * buffering so a normal post-mount debounced `watch` does not double-fetch.
 */
export function shouldReloadOnAck(message: ServerMessage, sessionId: string, buffering: boolean): boolean {
  if (message.kind === 'subscribed') return message.session_id === sessionId;
  if (message.kind === 'watching') return buffering && message.session_ids.includes(sessionId);
  return false;
}

export interface SessionSyncOptions {
  api: Pick<ApiClient, 'listMessagesPage' | 'getSession'>;
  socket: Pick<MahcodeSocket, 'connectionState' | 'onMessage' | 'onState' | 'onResume' | 'subscribe'>;
  sessionId: string;
  store: SessionStore;
  onError: (message: string | null) => void;
  onHydrated: () => void;
}

export interface SessionSync {
  /** Re-subscribe and re-fetch; also restarts an exhausted retry. */
  resync: () => void;
  dispose: () => void;
}

export function startSessionSync({ api, socket, sessionId, store, onError, onHydrated }: SessionSyncOptions): SessionSync {
  const dispatch = store.dispatch;
  /** Non-null while a fetch is expected: events are held until history lands. */
  let buffer: ServerMessage[] | null = [];
  let generation = 0;
  /** A fetch started by an acknowledgement is in flight: later acks add nothing. */
  let ackLoading = false;
  let attempt = 0;
  let ackTimer: ReturnType<typeof setTimeout> | null = null;
  let retryTimer: ReturnType<typeof setTimeout> | null = null;
  let lastResume = -Infinity;
  /** Messages the last fetch returned complete: late deltas for them are repeats. */
  let settled = new Set<string>();
  /** A step streamed across a gap may have a hole: re-fetch when the turn ends. */
  let heal = false;

  let deltas: ServerMessage[] = [];
  let frame: number | ReturnType<typeof setTimeout> | null = null;

  const flushDeltas = () => {
    if (frame !== null) {
      if (typeof cancelAnimationFrame === 'function') cancelAnimationFrame(frame as number);
      else clearTimeout(frame as ReturnType<typeof setTimeout>);
      frame = null;
    }
    const queued = deltas;
    deltas = [];
    const now = Date.now();
    for (const message of queued) dispatch({ type: 'server', message, now });
  };

  const enqueueDelta = (message: ServerMessage) => {
    if (message.kind !== 'event' || (message.type !== 'token_delta' && message.type !== 'thinking_delta')) return;
    const last = deltas[deltas.length - 1];
    if (
      last &&
      last.kind === 'event' &&
      last.type === message.type &&
      last.session_id === message.session_id &&
      last.message_id === message.message_id
    ) {
      last.delta += message.delta;
    } else {
      deltas.push({ ...message });
    }
    if (frame === null) {
      frame =
        typeof requestAnimationFrame === 'function'
          ? requestAnimationFrame(flushDeltas)
          : setTimeout(flushDeltas, 16);
    }
  };

  /** True for an event whose effect the fetched history already contains. */
  const inHistory = (message: ServerMessage) => {
    if (message.kind !== 'event') return false;
    if (message.type === 'token_delta' || message.type === 'thinking_delta') {
      return settled.has(message.message_id);
    }
    if (message.type !== 'tool_started' || !settled.has(message.message_id)) return false;
    return store
      .getState()
      .items.some((item) => item.kind === 'assistant' && item.tools.some((t) => t.callId === message.call_id));
  };

  const apply = (message: ServerMessage) => {
    if (inHistory(message)) return;
    if (message.kind === 'event' && (message.type === 'token_delta' || message.type === 'thinking_delta')) {
      enqueueDelta(message);
      return;
    }
    flushDeltas();
    dispatch({ type: 'server', message, now: Date.now() });
  };

  const drainBuffer = () => {
    const held = buffer ?? [];
    buffer = null;
    for (const message of held) apply(message);
    flushDeltas();
  };

  const clearTimers = () => {
    if (ackTimer) clearTimeout(ackTimer);
    if (retryTimer) clearTimeout(retryTimer);
    ackTimer = null;
    retryTimer = null;
  };

  const fetchHistory = async () => {
    const shown = store.getState();
    const session = api.getSession(sessionId);
    const [page, record] = await Promise.all([
      api.listMessagesPage(sessionId, HISTORY_PAGE_SIZE),
      // A resync without the record would read as "not running" and drop the
      // streaming step, so it fails (and retries) instead.
      shown.loaded ? session : session.catch(() => null),
    ]);
    let messages: MessageRecord[] = page.messages;
    let hasMore = page.hasMore;
    for (let i = 0; i < MAX_CATCH_UP_PAGES && shown.loaded && hasMore; i += 1) {
      const oldest = messages[0];
      if (!oldest || reachesLoaded(shown.items, messages)) break;
      const older = await api.listMessagesPage(sessionId, HISTORY_PAGE_SIZE, oldest.id);
      messages = [...older.messages, ...messages];
      hasMore = older.hasMore;
    }
    return { messages, hasMore, session: record };
  };

  /** `fromAck`: the daemon has just re-sent pending prompts, so they are current. */
  const load = (fromAck: boolean) => {
    clearTimers();
    flushDeltas();
    buffer ??= [];
    ackLoading = fromAck;
    const current = ++generation;
    fetchHistory()
      .then(({ messages, hasMore, session }) => {
        if (current !== generation) return;
        ackLoading = false;
        attempt = 0;
        onError(null);
        const wasLoaded = store.getState().loaded;
        dispatch({ type: 'hydrate', messages, session, now: Date.now(), hasMore, keepPrompts: !fromAck });
        settled = new Set(messages.filter((m) => m.role === 'assistant').map((m) => m.id));
        heal = wasLoaded && store.getState().pendingIndex !== null;
        drainBuffer();
        onHydrated();
      })
      .catch((error: Error) => {
        if (current !== generation) return;
        ackLoading = false;
        const status = error instanceof ApiError ? error.status : 0;
        const delay = [400, 401, 403, 404].includes(status) ? undefined : RETRY_DELAYS_MS[attempt];
        const loaded = store.getState().loaded;
        // A shown transcript keeps streaming meanwhile; an empty one keeps buffering.
        if (loaded) drainBuffer();
        if (!loaded || delay === undefined) onError(error.message);
        if (delay === undefined) return;
        attempt += 1;
        retryTimer = setTimeout(() => load(false), delay);
      });
  };

  /** Hold events, (re)subscribe, and fetch on the ack or after a timeout. */
  const resync = () => {
    clearTimers();
    generation += 1;
    ackLoading = false;
    attempt = 0;
    flushDeltas();
    buffer ??= [];
    socket.subscribe(sessionId);
    if (socket.connectionState === 'open') ackTimer = setTimeout(() => load(false), ACK_TIMEOUT_MS);
    else load(false);
  };

  const offMessage = socket.onMessage((message) => {
    if (message.kind === 'pong') return;
    if (message.kind === 'subscribed' || message.kind === 'watching') {
      if (!ackLoading && shouldReloadOnAck(message, sessionId, buffer !== null)) load(true);
      return;
    }
    if (message.kind === 'event') {
      if (message.type === 'session_history_changed' && message.session_id === sessionId) {
        load(false);
        return;
      }
      const turnEnded =
        (message.type === 'turn_completed' && message.session_id === sessionId) ||
        (message.type === 'session_status_changed' && message.session_id === sessionId && message.status !== 'running');
      if (heal && turnEnded && !buffer) {
        heal = false;
        apply(message);
        load(false);
        return;
      }
    }
    if (buffer) buffer.push(message);
    else apply(message);
  });

  let first = true;
  const offState = socket.onState((connection) => {
    // The socket re-sends the subscription right after `open`; hold events
    // until the post-subscribe history fetch completes.
    if (connection === 'open' && !first) {
      clearTimers();
      generation += 1;
      ackLoading = false;
      attempt = 0;
      buffer ??= [];
      ackTimer = setTimeout(() => load(false), ACK_TIMEOUT_MS);
    }
    first = false;
  });

  const offResume = socket.onResume(() => {
    if (Date.now() - lastResume < RESUME_COALESCE_MS) return;
    lastResume = Date.now();
    resync();
  });

  resync();

  return {
    resync,
    dispose: () => {
      generation += 1;
      clearTimers();
      flushDeltas();
      offMessage();
      offState();
      offResume();
    },
  };
}
