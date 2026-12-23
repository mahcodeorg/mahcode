import { useEffect, useState } from 'react';
import { transportFor } from '../api/transportFor';
import { MahcodeSocket } from '../api/ws';
import type { ServerConfig } from '../store/servers';

/** The active host's live socket: connects per server, catches up on resume/online, disposes on change. */
export function useWorkspaceSocket(server: ServerConfig): MahcodeSocket | null {
  const [socket, setSocket] = useState<MahcodeSocket | null>(null);
  useEffect(() => {
    const next = new MahcodeSocket(server.baseUrl, server.token, { serverId: server.id, transport: transportFor(server) });
    next.connect();
    setSocket(next);
    const onVisible = () => {
      if (document.visibilityState === 'visible') next.resume();
    };
    // Back/forward cache restore: the page was frozen without a visibility change.
    const onPageShow = (event: PageTransitionEvent) => {
      if (event.persisted) next.resume();
    };
    document.addEventListener('visibilitychange', onVisible);
    window.addEventListener('online', onVisible);
    window.addEventListener('pageshow', onPageShow);
    return () => {
      document.removeEventListener('visibilitychange', onVisible);
      window.removeEventListener('online', onVisible);
      window.removeEventListener('pageshow', onPageShow);
      next.dispose();
    };
  }, [server]);
  return socket;
}
