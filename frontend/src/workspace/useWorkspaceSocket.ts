import { useEffect, useState } from 'react';
import { transportFor } from '../api/transportFor';
import { MahcodeSocket } from '../api/ws';
import type { ServerConfig } from '../store/servers';

/** The active host's live socket: connects per server, re-checks liveness on focus/online, disposes on change. */
export function useWorkspaceSocket(server: ServerConfig): MahcodeSocket | null {
  const [socket, setSocket] = useState<MahcodeSocket | null>(null);
  useEffect(() => {
    const next = new MahcodeSocket(server.baseUrl, server.token, { serverId: server.id, transport: transportFor(server) });
    next.connect();
    setSocket(next);
    const onVisible = () => {
      if (document.visibilityState === 'visible') next.checkLiveness();
    };
    document.addEventListener('visibilitychange', onVisible);
    window.addEventListener('online', onVisible);
    return () => {
      document.removeEventListener('visibilitychange', onVisible);
      window.removeEventListener('online', onVisible);
      next.dispose();
    };
  }, [server]);
  return socket;
}
