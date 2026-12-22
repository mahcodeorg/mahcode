import { describe, expect, it } from 'vitest';
import { IDLE_HOST, type HostSnapshot } from '../store/hosts';
import type { ServerConfig } from '../store/servers';
import { hostInfo, project, session, workspace } from '../testutil/hostFixtures';
import { buildHostSections, loadCollapsedHosts, saveCollapsedHosts, treeSessionsOf } from './hostSections';

const direct: ServerConfig = { id: 'a', name: 'Laptop', baseUrl: 'http://127.0.0.1:4040' };
const remote: ServerConfig = { id: 'b', name: 'Studio', baseUrl: 'http://studio:4040' };
const relay: ServerConfig = {
  id: 'r',
  name: 'Phone box (via relay)',
  baseUrl: 'relay://x',
  kind: 'relay',
  relaySecrets: { clientToken: 't', devicePrivateKey: 'k' },
} as ServerConfig;

const active = { projects: [project('p1')], workspaces: [workspace('w1', 'p1')], sessions: [session('s1', 'p1', 'w1', 'A')], connection: 'open' as const };
const remoteSnap: HostSnapshot = {
  ...IDLE_HOST,
  status: 'open',
  loaded: true,
  info: hostInfo('hb', { hostname: 'studio.tailnet' }),
  projects: [project('p2')],
  workspaces: [workspace('w2', 'p2'), { ...workspace('w3', 'p2'), archived_at: 'x' }],
  sessions: [session('s2', 'p2', 'w2', 'B')],
};

const base = { activeInfo: hostInfo('ha', { is_local_request: true }), probes: {}, authOf: () => ({ kind: 'ok' }) as never, collapsed: new Set<string>() };

describe('buildHostSections', () => {
  it('labels loopback hosts "Local <Platform>" and remote ones by name with hostname detail', () => {
    const [a, b] = buildHostSections({ ...base, servers: [direct, remote], activeId: 'a', active, snapshots: { b: remoteSnap } });
    expect(a).toMatchObject({ label: 'Local Linux', active: true, status: 'connected', count: 1 });
    expect(b).toMatchObject({ label: 'Studio', detail: 'studio.tailnet', status: 'connected', count: 1, active: false });
    expect(b?.sessions.map((s) => s.id)).toEqual(['s2']);
  });

  it('relay hosts that are not connected offer Connect and stay idle', () => {
    const [, r] = buildHostSections({ ...base, servers: [direct, relay], activeId: 'a', active, snapshots: {} });
    expect(r).toMatchObject({ relay: true, canConnect: true, status: 'idle' });
  });

  it('maps background connecting and error states and honours collapsed ids', () => {
    const snaps = { b: { ...remoteSnap, status: 'error', error: 'down' } as HostSnapshot };
    const [, b] = buildHostSections({ ...base, servers: [direct, remote], activeId: 'a', active, snapshots: snaps, collapsed: new Set(['b']) });
    expect(b).toMatchObject({ status: 'error', error: 'down', collapsed: true });
    const [, c] = buildHostSections({ ...base, servers: [direct, remote], activeId: 'a', active, snapshots: { b: { ...remoteSnap, status: 'connecting' } } });
    expect(c?.status).toBe('connecting');
  });

  it('persists collapsed hosts per device', () => {
    const map = new Map<string, string>();
    const store = { getItem: (k: string) => map.get(k) ?? null, setItem: (k: string, v: string) => void map.set(k, v) };
    saveCollapsedHosts(store, new Set(['b']));
    expect([...loadCollapsedHosts(store)]).toEqual(['b']);
  });

  it('treeSessionsOf shows attached sessions with hidden=false and hides hidden=true or legacy attached', () => {
    const plain = session('s1', 'p1', 'w1', 'Plain');
    const visibleAttached = { ...session('s2', 'p1', 'w1', 'Visible'), owner_session_id: 's1', hidden: false };
    const hiddenAttached = { ...session('s3', 'p1', 'w1', 'Hidden'), owner_session_id: 's1', hidden: true };
    const legacyAttached = { ...session('s4', 'p1', 'w1', 'Legacy'), owner_session_id: 's1' };
    expect(treeSessionsOf([plain, visibleAttached, hiddenAttached, legacyAttached]).map((s) => s.id)).toEqual([
      's1',
      's2',
    ]);
  });
});
