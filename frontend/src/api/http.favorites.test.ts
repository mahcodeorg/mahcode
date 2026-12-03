import { afterEach, describe, expect, it } from 'vitest';
import { resetAuthStates } from '../store/authState';
import { ApiClient } from './http';
import type { RequestInit, Transport, TransportResponse } from './transport';

function mockTransport(responses: { status: number; body?: unknown }[]) {
  const calls: { method: string; path: string; body: unknown }[] = [];
  const transport: Transport = {
    kind: 'direct',
    async request(method: string, path: string, init: RequestInit): Promise<TransportResponse> {
      calls.push({ method, path, body: init.body === undefined ? undefined : JSON.parse(init.body) });
      const next = responses.shift() ?? { status: 200, body: {} };
      const text = next.body === undefined ? '' : JSON.stringify(next.body);
      return { status: next.status, headers: { get: () => null }, text: async () => text, arrayBuffer: async () => new ArrayBuffer(0) };
    },
    openSocket() {
      throw new Error('unused');
    },
  };
  return { transport, calls };
}

const SERVER = { id: 'fav-srv', baseUrl: 'http://127.0.0.1:4040' };
afterEach(() => resetAuthStates());

describe('ApiClient favorite models', () => {
  it('reads and replaces the favorites list', async () => {
    const { transport, calls } = mockTransport([
      { status: 200, body: { models: ['codex/gpt-5'] } },
      { status: 200, body: { models: ['codex/gpt-5', 'wirellm/smart'] } },
    ]);
    const api = new ApiClient(SERVER, transport);
    await expect(api.getFavoriteModels()).resolves.toEqual(['codex/gpt-5']);
    await expect(api.setFavoriteModels(['codex/gpt-5', 'wirellm/smart', 'codex/gpt-5'])).resolves.toEqual(['codex/gpt-5', 'wirellm/smart']);
    expect(calls).toEqual([
      { method: 'GET', path: '/api/models/favorites', body: undefined },
      { method: 'PUT', path: '/api/models/favorites', body: { models: ['codex/gpt-5', 'wirellm/smart', 'codex/gpt-5'] } },
    ]);
  });

  it('tolerates a body without a models field', async () => {
    const { transport } = mockTransport([{ status: 200, body: {} }]);
    await expect(new ApiClient(SERVER, transport).getFavoriteModels()).resolves.toEqual([]);
  });
});
