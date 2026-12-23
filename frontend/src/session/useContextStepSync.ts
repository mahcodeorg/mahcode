// Settles a compaction's Bot Context step when its events may have been missed:
// asks `GET .../context` when the card appears, the compaction ends, the socket
// reconnects or the app resumes. No polling.

import { useEffect } from 'react';
import { getBotContext } from '../api/botContext';
import type { ApiClient } from '../api/http';
import type { MahcodeSocket } from '../api/ws';
import type { SessionStore } from './sessionStore';

export function useContextStepSync(
  api: ApiClient,
  socket: MahcodeSocket,
  store: SessionStore,
  botId: string | null,
  compacting: boolean,
  contextStatus: string | null,
) {
  const running = contextStatus === 'running';
  useEffect(() => {
    if (!botId) return;
    let active = true;
    const check = () => {
      const { compacting: busy, compactionSteps } = store.getState();
      const seen = compactionSteps?.context ?? null;
      if (!busy && seen?.status !== 'running') return;
      getBotContext(api.workspaceClient(), botId)
        .then((context) => {
          if (!active) return;
          store.dispatch({ type: 'context_status', updating: context.updating, lastError: context.last_error, seen });
        })
        // The next reconnect or resume asks again; the card can be dismissed.
        .catch(() => undefined);
    };
    check();
    const offState = socket.onState((state) => {
      if (state === 'open') check();
    });
    const offResume = socket.onResume(check);
    return () => {
      active = false;
      offState();
      offResume();
    };
  }, [api, socket, store, botId, compacting, running]);
}
