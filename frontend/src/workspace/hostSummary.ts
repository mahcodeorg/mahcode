// What the palette and status bar need to know about every configured host:
// a display label, whether it is reachable, and (for background hosts) the
// data to search. Pure so it can be tested without a connection.

import type { HostInfo } from '../api/workspaces';
import type { ConnectionState } from '../api/ws';
import type { PaletteHostData } from '../components/palette/buildPaletteItems';
import { formatHostLabel } from '../sidebar/multiHost';
import type { HostSnapshot } from '../store/hosts';
import type { ServerConfig } from '../store/servers';

export interface HostSummary {
  activeLabel: string;
  total: number;
  /** Active connection open plus background hosts whose snapshot is open. */
  reachable: number;
  /** Every configured host except the active one, with whatever data is loaded. */
  others: PaletteHostData[];
}

export function hostLabelOf(server: ServerConfig, info: HostInfo | null | undefined): string {
  return info ? formatHostLabel(info, server.name).label : server.name;
}

export function buildHostSummary(input: {
  servers: readonly ServerConfig[];
  activeId: string;
  activeInfo: HostInfo | null;
  activeConnection: ConnectionState;
  snapshots: Readonly<Record<string, HostSnapshot | undefined>>;
}): HostSummary {
  const { servers, activeId, snapshots } = input;
  const active = servers.find((s) => s.id === activeId);
  let reachable = input.activeConnection === 'open' ? 1 : 0;
  const others: PaletteHostData[] = [];
  for (const server of servers) {
    if (server.id === activeId) continue;
    const snap = snapshots[server.id];
    if (snap?.status === 'open') reachable += 1;
    others.push({
      id: server.id,
      label: hostLabelOf(server, snap?.info),
      projects: snap?.projects ?? [],
      workspaces: snap?.workspaces ?? [],
      sessions: snap?.sessions ?? [],
    });
  }
  return {
    activeLabel: active ? hostLabelOf(active, input.activeInfo) : '',
    total: servers.length,
    reachable,
    others,
  };
}
