import { describe, expect, it } from 'vitest';
import { IDLE_HOST } from '../store/hosts';
import type { ServerConfig } from '../store/servers';
import { buildHostSummary } from './hostSummary';
import { applyProcessEvent, seedProcesses } from './processCount';
import type { BackgroundProcess } from '../api/types';

const servers: ServerConfig[] = [
  { id: 'a', name: 'Alpha', baseUrl: 'http://a', token: 't' },
  { id: 'b', name: 'Beta', baseUrl: 'http://b', token: 't' },
  { id: 'c', name: 'Gamma', baseUrl: 'http://c', token: 't' },
];

describe('buildHostSummary', () => {
  it('counts reachable hosts and lists the others', () => {
    const summary = buildHostSummary({
      servers,
      activeId: 'a',
      activeInfo: null,
      activeConnection: 'open',
      snapshots: { b: { ...IDLE_HOST, status: 'open' }, c: { ...IDLE_HOST, status: 'error' } },
    });
    expect(summary).toMatchObject({ activeLabel: 'Alpha', total: 3, reachable: 2 });
    expect(summary.others.map((o) => o.label)).toEqual(['Beta', 'Gamma']);
  });

  it('does not count an offline active host', () => {
    const summary = buildHostSummary({ servers, activeId: 'a', activeInfo: null, activeConnection: 'closed', snapshots: {} });
    expect(summary.reachable).toBe(0);
  });
});

describe('running process ids', () => {
  const proc = (id: string, status: BackgroundProcess['status']) => ({ id, status }) as BackgroundProcess;
  it('tracks start and finish events idempotently', () => {
    let ids = applyProcessEvent(new Set(), { type: 'process_started', process: proc('p1', 'running') });
    ids = applyProcessEvent(ids, { type: 'process_started', process: proc('p1', 'running') });
    expect(ids.size).toBe(1);
    ids = applyProcessEvent(ids, { type: 'process_finished', process: proc('p1', 'exited') });
    expect(ids.size).toBe(0);
    expect(seedProcesses(new Set(['x']), [proc('x', 'killed'), proc('y', 'running')])).toEqual(new Set(['y']));
  });
});
