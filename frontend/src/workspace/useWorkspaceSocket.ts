import { useEffect, useState } from 'react';
import { transportFor } from '../api/transportFor';
import { MahcodeSocket } from '../api/ws';
import type { ServerConfig } from '../store/servers';

/** The active host's live socket: connects per server, disposes on change. The socket handles app wakes itself. */
export function useWorkspaceSocket(server: ServerConfig): MahcodeSocket | null {
  const [socket, setSocket] = useState<MahcodeSocket | null>(null);
  useEffect(() => {
    const next = new MahcodeSocket(server.baseUrl, server.token, { serverId: server.id, transport: transportFor(server) });
    next.connect();
    setSocket(next);
    return () => next.dispose();
  }, [server]);
  return socket;
}
