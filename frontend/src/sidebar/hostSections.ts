// Model of the per-host sections of the sidebar (§5.2): one section per
// configured server with its label, health and project/workspace/session data.

import type { ProjectRecord, SessionRecord } from '../api/types';
import type { HostInfo, WorkspaceRecord } from '../api/workspaces';
import type { ConnectionState } from '../api/ws';
import { tabStatus, type ProbeResult, type TabStatus } from '../components/layout/sidebar/serverTabModel';
import type { AuthState } from '../store/authState';
import type { HostSnapshot } from '../store/hosts';
import { needsToken, type ServerConfig } from '../store/servers';
import { isHiddenSession } from '../session/sidebarModel';
import { formatHostLabel } from './multiHost';

export interface HostSection {
  id: string;
  label: string;
  /** Muted detail (hostname) next to the label. */
  detail?: string;
  relay: boolean;
  active: boolean;
  status: TabStatus;
  /** A relay host that has not been connected yet: show "Connect". */
  canConnect: boolean;
  error: string | null;
  collapsed: boolean;
  /** Workspaces shown under the header. */
  count: number;
  projects: ProjectRecord[];
  workspaces: WorkspaceRecord[];
  sessions: SessionRecord[];
}

export interface ActiveHostData {
  projects: ProjectRecord[];
  workspaces: WorkspaceRecord[];
  sessions: SessionRecord[];
  connection: ConnectionState;
}

export interface HostSectionInput {
  servers: readonly ServerConfig[];
  activeId: string;
  active: ActiveHostData;
  /** Background snapshots by server id. */
  snapshots: Readonly<Record<string, HostSnapshot | undefined>>;
  /** `GET /api/host` of the active daemon (background ones carry theirs). */
  activeInfo: HostInfo | null;
  probes: Readonly<Record<string, ProbeResult | undefined>>;
  authOf: (id: string) => AuthState;
  collapsed: ReadonlySet<string>;
}

/** Top-level sessions only: children and hidden worker sessions nest elsewhere. */
export function treeSessionsOf(sessions: readonly SessionRecord[]): SessionRecord[] {
  return sessions.filter((s) => !s.parent_session_id && !isHiddenSession(s));
}

export function buildHostSections(input: HostSectionInput): HostSection[] {
  return input.servers.map((server) => {
    const active = server.id === input.activeId;
    const snap = input.snapshots[server.id];
    const info = active ? input.activeInfo : (snap?.info ?? null);
    const formatted = info ? formatHostLabel(info, server.name) : { label: server.name };
    const relay = server.kind === 'relay';
    const missing = needsToken(server);
    let status = tabStatus({
      active,
      auth: input.authOf(server.id),
      connection: active ? input.active.connection : undefined,
      probe: input.probes[server.id],
      missingCredentials: missing,
    });
    if (!active && !missing && status !== 'error') {
      if (snap?.status === 'open') status = 'connected';
      else if (snap?.status === 'connecting') status = 'connecting';
      else if (snap?.status === 'error') status = 'error';
    }
    const data = active ? input.active : snap;
    const workspaces = data?.workspaces ?? [];
    return {
      id: server.id,
      label: formatted.label,
      detail: formatted.detail,
      relay,
      active,
      status,
      canConnect: !active && relay && !missing && (!snap || snap.status === 'idle'),
      error: snap?.error ?? null,
      collapsed: input.collapsed.has(server.id),
      count: workspaces.filter((w) => !w.archived_at).length,
      projects: data?.projects ?? [],
      workspaces,
      sessions: active ? treeSessionsOf(input.active.sessions) : treeSessionsOf(snap?.sessions ?? []),
    };
  });
}

const COLLAPSED_KEY = 'mahcode.hostsCollapsed.v1';

interface Store {
  getItem(key: string): string | null;
  setItem(key: string, value: string): void;
}

/** Collapsed host headers are a per-device preference (localStorage). */
export function loadCollapsedHosts(store: Store | null): Set<string> {
  try {
    const parsed: unknown = JSON.parse(store?.getItem(COLLAPSED_KEY) ?? '[]');
    return new Set(Array.isArray(parsed) ? parsed.filter((v): v is string => typeof v === 'string') : []);
  } catch {
    return new Set();
  }
}

export function saveCollapsedHosts(store: Store | null, ids: ReadonlySet<string>): void {
  try {
    store?.setItem(COLLAPSED_KEY, JSON.stringify([...ids]));
  } catch {
    /* only a convenience */
  }
}
