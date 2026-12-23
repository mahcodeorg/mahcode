import { afterEach, describe, expect, it } from 'vitest';
import { resetAuthStates } from '../store/authState';
import { ApiClient } from './http';
import type { RequestInit, Transport, TransportResponse } from './transport';
import type { ProviderUsage, UsageHistory, UsageOverview } from './usage';

interface Call {
  method: string;
  path: string;
  body: unknown;
}

function mockTransport(responses: { status: number; body?: unknown }[]) {
  const calls: Call[] = [];
  const transport: Transport = {
    kind: 'direct',
    async request(method: string, path: string, init: RequestInit): Promise<TransportResponse> {
      calls.push({ method, path, body: init.body === undefined ? undefined : JSON.parse(init.body) });
      const next = responses.shift() ?? { status: 200, body: {} };
      const text = next.body === undefined ? '' : JSON.stringify(next.body);
      return {
        status: next.status,
        headers: { get: () => null },
        text: async () => text,
        arrayBuffer: async () => new ArrayBuffer(0),
      };
    },
    openSocket() {
      throw new Error('unused');
    },
  };
  return { transport, calls };
}

const SERVER = { id: 'usage-srv', baseUrl: 'http://127.0.0.1:4040' };
afterEach(() => resetAuthStates());

describe('ApiClient usage methods', () => {
  it('calls GET /api/usage, POST /api/usage/refresh, POST /api/usage/{provider}/refresh, and GET /api/usage/history', async () => {
    const overview: UsageOverview = { providers: [] };
    const provider: ProviderUsage = {
      id: 'claude',
      label: 'Claude',
      plan: 'Max',
      status: 'ok',
      message: null,
      fetched_at: '2026-12-23T00:00:00Z',
      can_refresh: true,
      groups: [],
      headline: null,
    };
    const history: UsageHistory = { points: [{ t: '2026-12-23T00:00:00Z', used_fraction: 0.4 }] };

    const { transport, calls } = mockTransport([
      { status: 200, body: overview },
      { status: 200, body: overview },
      { status: 200, body: provider },
      { status: 200, body: history },
    ]);
    const api = new ApiClient(SERVER, transport);

    expect(await api.getUsage()).toEqual(overview);
    expect(await api.refreshUsage()).toEqual(overview);
    expect(await api.refreshUsage('claude')).toEqual(provider);
    expect(await api.getUsageHistory({ provider: 'claude', window: '5h', since: '2026-12-16T00:00:00Z' })).toEqual(
      history,
    );

    expect(calls).toEqual([
      { method: 'GET', path: '/api/usage', body: undefined },
      { method: 'POST', path: '/api/usage/refresh', body: undefined },
      { method: 'POST', path: '/api/usage/claude/refresh', body: undefined },
      {
        method: 'GET',
        path: '/api/usage/history?provider=claude&window=5h&since=2026-12-16T00%3A00%3A00Z',
        body: undefined,
      },
    ]);
  });
});
