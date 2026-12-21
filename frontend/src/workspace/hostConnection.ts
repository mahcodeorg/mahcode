// One light background connection to a non-active daemon: loads host info,
// projects, workspaces and sessions, then keeps them live from the global
// WebSocket events. No session transcripts, tabs or panes are loaded here.

import type { ApiClient } from '../api/http';
import type { MahcodeSocket } from '../api/ws';
import { getHost, listWorkspaces } from '../api/workspacesHttp';
import { hostReducer, IDLE_HOST, type HostAction, type HostSnapshot } from '../store/hosts';
import type { ServerConfig } from '../store/servers';

export interface HostConnectionDeps {
  createApi: (server: ServerConfig) => ApiClient;
  createSocket: (server: ServerConfig) => MahcodeSocket;
  now?: () => string;
}

const REFRESH_DEBOUNCE_MS = 400;

export class HostConnection {
  private snapshot: HostSnapshot = IDLE_HOST;
  private api: ApiClient | null = null;
  private socket: MahcodeSocket | null = null;
  private offs: Array<() => void> = [];
  private timer: ReturnType<typeof setTimeout> | null = null;
  private generation = 0;

  constructor(
    readonly server: ServerConfig,
    private readonly deps: HostConnectionDeps,
    private readonly onChange: (id: string, snapshot: HostSnapshot) => void,
  ) {}

  get state(): HostSnapshot {
    return this.snapshot;
  }

  private dispatch(action: HostAction): void {
    const next = hostReducer(this.snapshot, action);
    if (next === this.snapshot) return;
    this.snapshot = next;
    this.onChange(this.server.id, next);
    if (next.stale && action.type === 'event') this.scheduleRefresh();
  }

  start(): void {
    if (this.socket) return;
    this.dispatch({ type: 'connecting' });
    const api = this.deps.createApi(this.server);
    const socket = this.deps.createSocket(this.server);
    this.api = api;
    this.socket = socket;
    let first = true;
    this.offs = [
      socket.onMessage((message) => {
        if (message.kind === 'event') this.dispatch({ type: 'event', event: message, nowIso: (this.deps.now ?? isoNow)() });
      }),
      socket.onState((state) => {
        this.dispatch({ type: 'socket', state });
        // Catch up on anything missed while disconnected.
        if (state === 'open' && !first) void this.refresh();
        first = false;
      }),
    ];
    socket.connect();
    void this.refresh();
  }

  /** Re-fetch everything now and nudge the socket out of its backoff. */
  reconnect(): void {
    if (!this.socket) return this.start();
    this.socket.reconnectNow();
    void this.refresh();
  }

  stop(): void {
    this.generation += 1;
    if (this.timer) clearTimeout(this.timer);
    this.timer = null;
    for (const off of this.offs) off();
    this.offs = [];
    this.socket?.dispose();
    this.socket = null;
    this.api = null;
    this.snapshot = IDLE_HOST;
  }

  private scheduleRefresh(): void {
    if (this.timer) clearTimeout(this.timer);
    this.timer = setTimeout(() => {
      this.timer = null;
      void this.refresh();
    }, REFRESH_DEBOUNCE_MS);
  }

  async refresh(): Promise<void> {
    const api = this.api;
    if (!api) return;
    const generation = this.generation;
    try {
      const client = api.workspaceClient();
      const [projects, sessions] = await Promise.all([api.listProjects(), api.listSessions()]);
      const [workspaces, info] = await Promise.all([
        Promise.all(
          projects.map((p) =>
            listWorkspaces(client, p.id, { include_external: true, include_archived: true }).catch(() => []),
          ),
        ),
        getHost(client).catch(() => null),
      ]);
      if (generation !== this.generation) return;
      if (info) this.dispatch({ type: 'info', info });
      this.dispatch({ type: 'loaded', projects, sessions, workspaces: workspaces.flat() });
    } catch (error) {
      if (generation === this.generation) this.dispatch({ type: 'failed', error: (error as Error).message });
    }
  }
}

function isoNow(): string {
  return new Date().toISOString();
}
