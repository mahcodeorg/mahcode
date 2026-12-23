// Settles a compaction's running Bot Context step when its end may have been
// missed: asks `GET .../context` when the step appears, the compaction ends, the
// socket reconnects or the app resumes. No polling.

import { useEffect, useState } from 'react';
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
): boolean {
  // While the history is still being read, a compaction does not wait for it.
  const [building, setBuilding] = useState(false);
  useEffect(() => {
    if (!botId || !compacting) return;
    let active = true;
    getBotContext(api.workspaceClient(), botId)
      .then((context) => active && setBuilding(context.building))
      .catch(() => undefined);
    return () => {
      active = false;
      setBuilding(false);
    };
  }, [api, botId, compacting]);

  const running = contextStatus === 'running';
  useEffect(() => {
    if (!botId) return;
    let active = true;
    const check = () => {
      const seen = store.getState().compactionSteps?.context;
      if (seen?.status !== 'running') return;
      getBotContext(api.workspaceClient(), botId)
        .then((context) => {
          if (!active) return;
          store.dispatch({ type: 'context_status', updating: context.updating, lastError: context.last_error, seen });
        })
        // The next reconnect or resume asks again.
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

  return building;
}
