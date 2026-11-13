// React wiring for `ProbeScheduler`: probes the non-active direct servers'
// `/api/health` and pauses while the document is hidden. Relay servers are not
// probed (their channel only exists while selected) and show a grey dot.

import { useEffect, useMemo, useRef, useState } from 'react';
import { ApiError } from '../api/errors';
import { ApiClient } from '../api/http';
import type { ProbeResult } from '../components/layout/sidebar/serverTabModel';
import { getAuthState } from '../store/authState';
import { needsToken, type ServerConfig } from '../store/servers';
import { ProbeScheduler } from './probeScheduler';

/** Whether a server can be health-probed in the background at all. */
export function isProbeable(server: ServerConfig): boolean {
  return server.kind !== 'relay' && !needsToken(server);
}

/** Maps a probe failure to a tab result: 401/429 are auth problems. */
export function probeResultOf(error: unknown): ProbeResult {
  if (error instanceof ApiError && (error.status === 401 || error.status === 429)) return 'rejected';
  return 'unreachable';
}

export function useServerProbes(servers: readonly ServerConfig[], activeId: string): Record<string, ProbeResult | undefined> {
  const [probes, setProbes] = useState<Record<string, ProbeResult | undefined>>({});
  const serversRef = useRef(servers);
  serversRef.current = servers;

  const scheduler = useMemo(
    () =>
      new ProbeScheduler({
        isBlocked: (id) => getAuthState(id).kind !== 'ok',
        probe: async (id) => {
          const server = serversRef.current.find((s) => s.id === id);
          if (!server) return 'unreachable';
          try {
            await new ApiClient(server).health();
            return 'ok';
          } catch (error) {
            return probeResultOf(error);
          }
        },
        onResult: (id, result) => setProbes((current) => (current[id] === result ? current : { ...current, [id]: result })),
      }),
    [],
  );

  useEffect(() => {
    const hidden = () => typeof document !== 'undefined' && document.visibilityState === 'hidden';
    scheduler.setHidden(hidden());
    scheduler.start();
    const onVisibility = () => scheduler.setHidden(hidden());
    document.addEventListener('visibilitychange', onVisibility);
    return () => {
      document.removeEventListener('visibilitychange', onVisibility);
      scheduler.stop();
    };
  }, [scheduler]);

  const targetKey = servers
    .filter((s) => s.id !== activeId && isProbeable(s))
    .map((s) => s.id)
    .join(',');
  useEffect(() => scheduler.setTargets(targetKey ? targetKey.split(',') : []), [scheduler, targetKey]);

  return probes;
}
