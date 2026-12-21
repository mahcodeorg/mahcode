import { describe, expect, it, vi } from 'vitest';
import type { ApiClient } from '../api/http';
import type { MahcodeSocket } from '../api/ws';
import type { HostSnapshot } from '../store/hosts';
import type { ServerConfig } from '../store/servers';
import { hostInfo, project, session, workspace } from '../testutil/hostFixtures';
import { HostConnection } from './hostConnection';

const server: ServerConfig = { id: 'srv', name: 'Box', baseUrl: 'http://box:4040' };

function fakeSocket() {
  const messages = new Set<(m: unknown) => void>();
  const states = new Set<(s: string) => void>();
  const socket = {
    connect: vi.fn(),
    dispose: vi.fn(),
    reconnectNow: vi.fn(),
    onMessage: (fn: (m: unknown) => void) => (messages.add(fn), () => messages.delete(fn)),
    onState: (fn: (s: string) => void) => (states.add(fn), () => states.delete(fn)),
  };
  return {
    socket: socket as unknown as MahcodeSocket,
    raw: socket,
    emit: (m: unknown) => messages.forEach((f) => f(m)),
    state: (s: string) => states.forEach((f) => f(s)),
  };
}

function fakeApi(fail = false) {
  const request = vi.fn(async (_method: string, path: string) => {
    if (path.endsWith('/host')) return hostInfo('h1', { is_local_request: true });
    return [workspace('w1', 'p1')];
  });
  const api = {
    listProjects: vi.fn(async () => {
      if (fail) throw new Error('unreachable');
      return [project('p1')];
    }),
    listSessions: vi.fn(async () => [session('s1', 'p1', 'w1', 'One')]),
    workspaceClient: () => ({ request }),
  };
  return api as unknown as ApiClient;
}

const flush = () => new Promise((r) => setTimeout(r, 0));

describe('HostConnection', () => {
  it('connects, loads lists and applies live events', async () => {
    const sock = fakeSocket();
    const seen: HostSnapshot[] = [];
    const conn = new HostConnection(server, { createApi: () => fakeApi(), createSocket: () => sock.socket }, (_id, s) => seen.push(s));
    conn.start();
    expect(conn.state.status).toBe('connecting');
    expect(sock.raw.connect).toHaveBeenCalled();
    await flush();
    expect(conn.state).toMatchObject({ status: 'open', loaded: true });
    expect(conn.state.info?.is_local_request).toBe(true);
    expect(conn.state.workspaces).toHaveLength(1);
    sock.emit({ kind: 'event', type: 'session_status_changed', session_id: 's1', status: 'running' });
    expect(conn.state.sessions[0]?.status).toBe('running');
  });

  it('reports an error state when loading fails and stop() resets', async () => {
    const sock = fakeSocket();
    const conn = new HostConnection(server, { createApi: () => fakeApi(true), createSocket: () => sock.socket }, () => undefined);
    conn.start();
    await flush();
    expect(conn.state).toMatchObject({ status: 'error', error: 'unreachable' });
    conn.stop();
    expect(sock.raw.dispose).toHaveBeenCalled();
    expect(conn.state.status).toBe('idle');
  });

  it('reconnect nudges the socket and refetches', async () => {
    const sock = fakeSocket();
    const api = fakeApi();
    const conn = new HostConnection(server, { createApi: () => api, createSocket: () => sock.socket }, () => undefined);
    conn.start();
    await flush();
    conn.reconnect();
    expect(sock.raw.reconnectNow).toHaveBeenCalled();
    await flush();
    expect(api.listProjects).toHaveBeenCalledTimes(2);
  });
});
