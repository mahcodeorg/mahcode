// Live tab list for the sidebar server strip plus the Cmd/Ctrl+1..9 shortcut.

import { useEffect, useMemo } from 'react';
import type { ConnectionState } from '../../api/ws';
import { useAuthClock } from '../../session/useAuthState';
import { useServerProbes } from '../../session/useServerProbes';
import { getAuthState } from '../../store/authState';
import type { ServerConfig } from '../../store/servers';
import { buildServerTabs, isApplePlatform, serverShortcutIndex, type ProbeResult, type ServerTab } from './sidebar/serverTabModel';

export function useServerTabs({
  servers,
  activeId,
  connection,
  onSelect,
}: {
  servers: readonly ServerConfig[];
  activeId: string;
  connection: ConnectionState;
  onSelect: (id: string) => void;
}): { tabs: ServerTab[]; mac: boolean; probes: Record<string, ProbeResult | undefined> } {
  const mac = useMemo(() => isApplePlatform(), []);
  const probes = useServerProbes(servers, activeId);
  const now = useAuthClock();
  const tabs = useMemo(
    () => buildServerTabs({ servers, activeId, connection, probes, mac, authOf: (id) => getAuthState(id, now) }),
    [servers, activeId, connection, probes, mac, now],
  );

  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if (event.defaultPrevented) return;
      const index = serverShortcutIndex(event, mac);
      if (index === null || index >= servers.length) return;
      event.preventDefault();
      const target = servers[index];
      if (target && target.id !== activeId) onSelect(target.id);
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [servers, activeId, mac, onSelect]);

  return { tabs, mac, probes };
}
