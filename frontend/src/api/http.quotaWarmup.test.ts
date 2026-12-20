import { afterEach, describe, expect, it } from 'vitest';
import { resetAuthStates } from '../store/authState';
import { ApiClient } from './http';
import type { RequestInit, Transport, TransportResponse } from './transport';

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

const SERVER = { id: 'quota-srv', baseUrl: 'http://127.0.0.1:4040' };
afterEach(() => resetAuthStates());

describe('ApiClient quota warm-up', () => {
  it('calls GET and PUT /api/antigravity/quota-warmup', async () => {
    const settings = { enabled: true, model: 'antigravity/gemini-4-neon-low' };
    const { transport, calls } = mockTransport([
      { status: 200, body: { enabled: false, model: null } },
      { status: 200, body: settings },
    ]);
    const api = new ApiClient(SERVER, transport);

    expect(await api.getQuotaWarmupSettings()).toEqual({ enabled: false, model: null });
    expect(await api.updateQuotaWarmupSettings(settings)).toEqual(settings);

    expect(calls).toEqual([
      { method: 'GET', path: '/api/antigravity/quota-warmup', body: undefined },
      { method: 'PUT', path: '/api/antigravity/quota-warmup', body: settings },
    ]);
  });
});
