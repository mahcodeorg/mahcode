import { afterEach, describe, expect, it } from 'vitest';
import { resetAuthStates } from '../store/authState';
import { ApiClient, ApiError } from './http';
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

const SERVER = { id: 'mem-srv', baseUrl: 'http://127.0.0.1:4040' };
afterEach(() => resetAuthStates());

describe('ApiClient memory & reflection', () => {
  it('calls all memory and reflection endpoints with expected paths and payloads', async () => {
    const settings = {
      enabled: true,
      model: 'openai/gpt-4o-mini',
      run_at: '03:00',
      min_idle_minutes: 60,
      max_sessions_per_run: 50,
      expose_to_agents: true,
    };
    const { transport, calls } = mockTransport([
      { status: 200, body: settings },
      { status: 200, body: settings },
      { status: 202, body: { started: true } },
      { status: 200, body: { runs: [{ id: 'r1' }] } },
      { status: 200, body: { memories: [{ id: 'm1' }] } },
      { status: 200, body: { memories: [] } },
      { status: 201, body: { id: 'm2' } },
      { status: 200, body: { id: 'm2', status: 'pinned' } },
      { status: 204 },
    ]);
    const api = new ApiClient(SERVER, transport);

    expect(await api.getMemorySettings()).toEqual(settings);
    expect(await api.updateMemorySettings(settings)).toEqual(settings);
    expect(await api.triggerMemoryReflection()).toEqual({ started: true });
    expect(await api.listMemoryRuns(5)).toEqual([{ id: 'r1' }]);
    expect(await api.listMemories()).toEqual([{ id: 'm1' }]);
    expect(
      await api.listMemories({
        scope: 'project',
        project_id: 'p 1',
        status: 'active,pinned',
        kind: 'workflow',
        q: 'cargo test',
        limit: 25,
        offset: 10,
      }),
    ).toEqual([]);
    expect(await api.createMemory({ scope: 'global', kind: 'coding_style', content: 'Prefer early returns' })).toEqual({
      id: 'm2',
    });
    expect(await api.updateMemory('m2', { status: 'pinned' })).toEqual({ id: 'm2', status: 'pinned' });
    await api.deleteMemory('m2');

    expect(calls).toEqual([
      { method: 'GET', path: '/api/memory/settings', body: undefined },
      { method: 'PUT', path: '/api/memory/settings', body: settings },
      { method: 'POST', path: '/api/memory/reflect', body: undefined },
      { method: 'GET', path: '/api/memory/runs?limit=5', body: undefined },
      { method: 'GET', path: '/api/memories', body: undefined },
      {
        method: 'GET',
        path: '/api/memories?scope=project&project_id=p+1&status=active%2Cpinned&kind=workflow&q=cargo+test&limit=25&offset=10',
        body: undefined,
      },
      {
        method: 'POST',
        path: '/api/memories',
        body: { scope: 'global', kind: 'coding_style', content: 'Prefer early returns' },
      },
      { method: 'PATCH', path: '/api/memories/m2', body: { status: 'pinned' } },
      { method: 'DELETE', path: '/api/memories/m2', body: undefined },
    ]);
  });

  it('exposes 400 and 409 error codes and messages', async () => {
    const { transport } = mockTransport([
      {
        status: 400,
        body: {
          error: 'invalid_input',
          message: 'reflection model cannot use external CLI engine Claude Code',
        },
      },
      {
        status: 409,
        body: { error: 'already_running', message: 'reflection run already in progress' },
      },
    ]);
    const api = new ApiClient(SERVER, transport);

    const err400 = await api
      .updateMemorySettings({
        enabled: true,
        model: 'claude-code/sonnet',
        run_at: '03:00',
        min_idle_minutes: 60,
        max_sessions_per_run: 50,
        expose_to_agents: true,
      })
      .catch((e: unknown) => e);
    expect(err400).toBeInstanceOf(ApiError);
    expect((err400 as ApiError).status).toBe(400);
    expect((err400 as ApiError).detail).toContain('Claude Code');

    const err409 = await api.triggerMemoryReflection().catch((e: unknown) => e);
    expect(err409).toBeInstanceOf(ApiError);
    expect((err409 as ApiError).status).toBe(409);
    expect((err409 as ApiError).code).toBe('already_running');
  });
});
