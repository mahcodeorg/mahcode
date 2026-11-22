// Background processes of a session: one `GET /processes` on open (and on
// socket reconnect / tab focus), then live `process_started`,
// `process_output` and `process_finished` events merged in.

import { useCallback, useEffect, useRef, useState } from 'react';
import type { ApiClient } from '../api/http';
import type { BackgroundProcess } from '../api/types';
import type { MahcodeSocket } from '../api/ws';
import { applyProcessMessage, EMPTY_PROCESSES, mergeSnapshot, upsertProcess, type ProcessState } from './processModel';

export interface SessionProcesses extends ProcessState {
  /** Re-read the session's processes. */
  reload: () => void;
  /** Applies a record returned by a REST call (e.g. kill) before its event arrives. */
  upsert: (process: BackgroundProcess) => void;
}

export function useSessionProcesses({ api, socket, sessionId }: { api: ApiClient; socket: MahcodeSocket; sessionId: string }): SessionProcesses {
  const [state, setState] = useState<ProcessState>(EMPTY_PROCESSES);
  const token = useRef(0);

  const reload = useCallback(() => {
    const id = ++token.current;
    const requestedAt = Date.now() - 5_000; // margin for clock skew vs the daemon
    api
      .listSessionProcesses(sessionId)
      .then((list) => {
        if (id === token.current) setState((prev) => mergeSnapshot(prev, Array.isArray(list) ? list : [], requestedAt));
      })
      .catch(() => undefined); // Older daemons have no route; the section just stays hidden.
  }, [api, sessionId]);

  useEffect(() => {
    setState(EMPTY_PROCESSES);
    const offMessage = socket.onMessage((message) => setState((prev) => applyProcessMessage(prev, message, sessionId)));
    const offState = socket.onState((next) => {
      if (next === 'open') reload();
    });
    const onVisible = () => {
      if (document.visibilityState === 'visible') reload();
    };
    document.addEventListener('visibilitychange', onVisible);
    reload();
    return () => {
      offMessage();
      offState();
      document.removeEventListener('visibilitychange', onVisible);
      token.current++;
    };
  }, [socket, sessionId, reload]);

  const upsert = useCallback((process: BackgroundProcess) => setState((prev) => upsertProcess(prev, process)), []);

  return { ...state, reload, upsert };
}
