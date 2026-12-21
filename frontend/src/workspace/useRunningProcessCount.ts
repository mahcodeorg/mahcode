// Count of running background processes on the active daemon for the status
// bar: seeded from the sessions that are running, then kept live by events.

import { useEffect, useMemo, useRef, useState } from 'react';
import type { ApiClient } from '../api/http';
import type { BackgroundProcess, SessionRecord } from '../api/types';
import type { MahcodeSocket } from '../api/ws';
import { applyProcessEvent, seedProcesses, type RunningProcessIds } from './processCount';

const SEED_LIMIT = 12;

export function useRunningProcessCount(api: ApiClient, socket: MahcodeSocket, sessions: readonly SessionRecord[]): number {
  const [ids, setIds] = useState<RunningProcessIds>(new Set());
  const seeded = useRef(new Set<string>());
  useEffect(() => {
    seeded.current = new Set();
    setIds(new Set());
    return socket.onMessage((message) => setIds((prev) => applyProcessEvent(prev, message as { type?: string; process?: BackgroundProcess })));
  }, [socket]);

  const runningKey = useMemo(
    () => sessions.filter((s) => s.status === 'running').map((s) => s.id).slice(0, SEED_LIMIT).join(','),
    [sessions],
  );
  useEffect(() => {
    for (const id of runningKey ? runningKey.split(',') : []) {
      if (seeded.current.has(id)) continue;
      seeded.current.add(id);
      api
        .listSessionProcesses(id)
        .then((list) => setIds((prev) => seedProcesses(prev, Array.isArray(list) ? list : [])))
        .catch(() => undefined);
    }
  }, [api, runningKey]);
  return ids.size;
}
