// One bot's Context page: loaded from `GET .../context` and re-read when the
// daemon says it changed, or after a reconnect or app resume.

import { useCallback, useEffect, useRef, useState } from 'react';
import { getBotContext, type BotContext, type BotContextProgress } from '../api/botContext';
import type { ApiClient } from '../api/http';
import type { MahcodeSocket } from '../api/ws';

export type { BotContextProgress };

export interface BotContextHandle {
  botId: string | null;
  data: BotContext | null;
  loading: boolean;
  /** Why the last load failed; `data` may still hold an older copy. */
  error: string | null;
  progress: BotContextProgress | null;
  /** Bumped on every applied load, so dependent views re-read. */
  revision: number;
  refresh: () => void;
  /** Reflect an accepted "Update now" before its events arrive. */
  markUpdating: () => void;
}

interface State {
  botId: string | null;
  data: BotContext | null;
  error: string | null;
  progress: BotContextProgress | null;
  revision: number;
}

const empty = (botId: string | null): State => ({ botId, data: null, error: null, progress: null, revision: 0 });

/** `botId` is null when Bot Context is off: nothing is fetched. */
export function useBotContext(api: ApiClient, socket: MahcodeSocket | undefined, botId: string | null): BotContextHandle {
  const [stored, setState] = useState<State>(() => empty(botId));
  const state = stored.botId === botId ? stored : empty(botId);
  const seqRef = useRef(0);

  const refresh = useCallback(() => {
    if (!botId) return;
    const seq = ++seqRef.current;
    const patch = (next: (prev: State) => Partial<State>) => {
      // Only the newest request may apply: a slower, older response is stale.
      if (seq !== seqRef.current) return;
      setState((prev) => {
        const base = prev.botId === botId ? prev : empty(botId);
        return { ...base, ...next(base) };
      });
    };
    getBotContext(api.workspaceClient(), botId).then(
      (data) =>
        patch((prev) => ({
          data,
          error: null,
          // A live event is newer than what the fetch may have read.
          progress: data.updating ? (prev.progress ?? data.progress ?? null) : null,
          revision: prev.revision + 1,
        })),
      (error: Error) => patch(() => ({ error: error.message || 'Could not load Bot Context' })),
    );
  }, [api, botId]);

  const setUpdating = useCallback(
    (updating: boolean) =>
      setState((prev) =>
        prev.botId === botId && prev.data ? { ...prev, progress: null, data: { ...prev.data, updating } } : prev,
      ),
    [botId],
  );
  const markUpdating = useCallback(() => {
    setUpdating(true);
    refresh();
  }, [setUpdating, refresh]);

  useEffect(() => {
    refresh();
    if (!botId || !socket) return;
    const offMessage = socket.onMessage((message) => {
      if (message.kind !== 'event' || !('bot_id' in message) || message.bot_id !== botId) return;
      switch (message.type) {
        case 'bot_context_progress': {
          const { stage, chunk, chunks, retry, queued } = message;
          const progress = { stage, chunk, chunks, retry, queued };
          setState((prev) =>
            prev.botId === botId && prev.data ? { ...prev, progress, data: { ...prev.data, updating: true } } : prev,
          );
          // The previous part is committed: the history read so far moved on.
          if (stage === 'reading' && chunk > 1) refresh();
          break;
        }
        case 'bot_context_update_started':
          setUpdating(true);
          refresh();
          break;
        case 'bot_context_update_finished': {
          // With the outcome, so nothing shows a success that was a failure.
          const lastError = message.ok ? null : message.error;
          setState((prev) =>
            prev.botId === botId && prev.data
              ? { ...prev, progress: null, data: { ...prev.data, updating: false, last_error: lastError } }
              : prev,
          );
          refresh();
          break;
        }
        case 'bot_context_changed':
          refresh();
          break;
      }
    });
    const offState = socket.onState((connection) => {
      if (connection === 'open') refresh();
    });
    const offResume = socket.onResume(refresh);
    return () => {
      seqRef.current += 1;
      offMessage();
      offState();
      offResume();
    };
  }, [socket, botId, refresh, setUpdating]);

  return {
    botId,
    data: state.data,
    loading: botId !== null && !state.data && !state.error,
    error: state.error,
    progress: state.progress,
    revision: state.revision,
    refresh,
    markUpdating,
  };
}
