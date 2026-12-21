// Glue between the host registry and the sidebar: builds the per-host
// sections (only for >= 2 hosts on desktop) and the click/menu handlers.

import { useCallback, useEffect, useMemo, useState } from 'react';
import type { ApiClient } from '../api/http';
import type { SessionRecord } from '../api/types';
import type { WorkspaceRecord } from '../api/workspaces';
import type { ConnectionState } from '../api/ws';
import type { HostHeaderActions } from '../components/sidebar/HostHeader';
import { useAuthClock } from '../session/useAuthState';
import { buildHostSections, loadCollapsedHosts, saveCollapsedHosts, type HostSection } from '../sidebar/hostSections';
import { getAuthState } from '../store/authState';
import { browserStore, type ServerConfig } from '../store/servers';
import type { ProjectRecord } from '../api/types';
import type { ProbeResult } from '../components/layout/sidebar/serverTabModel';
import { consumeEditRequest, requestEditOnMount, openSessionOnHost, openWorkspaceOnHost } from './hostNavigation';
import { buildHostSummary, type HostSummary } from './hostSummary';
import { useHosts } from './useHosts';

export interface HostShellInput {
  servers: readonly ServerConfig[];
  server: ServerConfig;
  api: ApiClient;
  desktop: boolean;
  connection: ConnectionState;
  probes: Record<string, ProbeResult | undefined>;
  projects: ProjectRecord[];
  workspaces: WorkspaceRecord[];
  sessions: SessionRecord[];
  selectServer: (id: string) => void;
  selectActive: (workspaceId: string, sessionId: string) => void;
  openActiveWorkspace: (workspaceId: string) => void;
  editActive: () => void;
  reconnectActive: () => void;
  removeServer?: (id: string) => void;
}

export interface HostShell {
  sections: HostSection[] | undefined;
  actions: HostHeaderActions;
  onSelectHostSession: (hostId: string, workspaceId: string, sessionId: string) => void;
  onSelectHostWorkspace: (hostId: string, workspaceId: string) => void;
  /** Labels, reachability and background data of every configured host (palette, status bar). */
  summary: HostSummary;
}

export function useHostShell(input: HostShellInput): HostShell {
  const { servers, server, selectServer } = input;
  const hosts = useHosts(servers, server.id, input.api);
  const now = useAuthClock();
  const [collapsed, setCollapsed] = useState(() => loadCollapsedHosts(browserStore()));
  // "Edit server" chosen on this host's header while another host was active.
  const { editActive } = input;
  useEffect(() => {
    if (consumeEditRequest(server.id)) editActive();
  }, [server.id, editActive]);
  const showHeaders = input.desktop && servers.length >= 2;

  const sections = useMemo(
    () =>
      showHeaders
        ? buildHostSections({
            servers,
            activeId: server.id,
            active: {
              projects: input.projects,
              workspaces: input.workspaces,
              sessions: input.sessions,
              connection: input.connection,
            },
            snapshots: hosts.snapshots,
            activeInfo: hosts.activeInfo,
            probes: input.probes,
            authOf: (id) => getAuthState(id, now),
            collapsed,
          })
        : undefined,
    [showHeaders, servers, server.id, input.projects, input.workspaces, input.sessions, input.connection, hosts, input.probes, now, collapsed],
  );

  const nav = useCallback(
    () => ({
      activeHostId: server.id,
      store: browserStore(),
      switchHost: selectServer,
      select: input.selectActive,
    }),
    [server.id, selectServer, input.selectActive],
  );
  const onSelectHostSession = useCallback(
    (hostId: string, workspaceId: string, sessionId: string) => openSessionOnHost(nav(), hostId, workspaceId, sessionId),
    [nav],
  );
  const onSelectHostWorkspace = useCallback(
    (hostId: string, workspaceId: string) => {
      const first = hosts.snapshots[hostId]?.sessions.find((s) => s.workspace_id === workspaceId && !s.parent_session_id);
      openWorkspaceOnHost(nav(), hostId, workspaceId, first?.id ?? null, input.openActiveWorkspace);
    },
    [nav, hosts.snapshots, input.openActiveWorkspace],
  );

  const actions = useMemo<HostHeaderActions>(
    () => ({
      onToggle: (id) =>
        setCollapsed((current) => {
          const next = new Set(current);
          if (!next.delete(id)) next.add(id);
          saveCollapsedHosts(browserStore(), next);
          return next;
        }),
      onConnect: hosts.connect,
      onReconnect: (id) => (id === server.id ? input.reconnectActive() : hosts.reconnect(id)),
      onEdit: (id) => {
        if (id === server.id) return input.editActive();
        requestEditOnMount(id);
        selectServer(id);
      },
      onRemove: (id) => {
        const name = servers.find((s) => s.id === id)?.name ?? 'this server';
        if (input.removeServer && window.confirm(`Remove server "${name}"?`)) input.removeServer(id);
      },
    }),
    [hosts, server.id, servers, selectServer, input],
  );

  const summary = useMemo(
    () =>
      buildHostSummary({
        servers,
        activeId: server.id,
        activeInfo: hosts.activeInfo,
        activeConnection: input.connection,
        snapshots: hosts.snapshots,
      }),
    [servers, server.id, hosts.activeInfo, hosts.snapshots, input.connection],
  );

  return { sections, actions, onSelectHostSession, onSelectHostWorkspace, summary };
}
