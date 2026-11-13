import { afterEach, describe, expect, it } from 'vitest';
import { resetAuthStates } from '../store/authState';
import { ApiClient, ApiError } from './http';
import type { RequestInit, Transport, TransportResponse } from './transport';

interface Call {
  method: string;
  path: string;
  body: unknown;
}

/** Mock transport: records calls and answers from a queue. */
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

const SERVER = { id: 'auto-srv', baseUrl: 'http://127.0.0.1:4040' };
afterEach(() => resetAuthStates());

describe('ApiClient automations', () => {
  it('uses the documented paths and bodies', async () => {
    const { transport, calls } = mockTransport([
      { status: 200, body: { automations: [{ id: 'a1' }] } },
      { status: 200, body: { automations: [] } },
      { status: 201, body: { id: 'a2' } },
      { status: 200, body: { id: 'a2' } },
      { status: 200, body: { id: 'a2' } },
      { status: 204 },
      { status: 202, body: { run: { id: 'r1' } } },
      { status: 200, body: { runs: [{ id: 'r1' }] } },
      { status: 200, body: { valid: true, error: null, description: 'x', next_runs: [] } },
    ]);
    const api = new ApiClient(SERVER, transport);
    const schedule = { type: 'interval' as const, every_seconds: 600 };
    const input = { name: 'n', project_id: 'p1', prompt: 'go', schedule };

    expect(await api.listAutomations()).toEqual([{ id: 'a1' }]);
    expect(await api.listAutomations('p 1')).toEqual([]);
    expect(await api.createAutomation(input)).toEqual({ id: 'a2' });
    await api.getAutomation('a2');
    await api.updateAutomation('a2', { session_ttl_seconds: null });
    await api.deleteAutomation('a2');
    expect(await api.runAutomation('a2')).toEqual({ id: 'r1' });
    expect(await api.listAutomationRuns('a2')).toEqual([{ id: 'r1' }]);
    expect((await api.previewSchedule(schedule)).valid).toBe(true);

    expect(calls).toEqual([
      { method: 'GET', path: '/api/automations', body: undefined },
      { method: 'GET', path: '/api/automations?project_id=p%201', body: undefined },
      { method: 'POST', path: '/api/automations', body: input },
      { method: 'GET', path: '/api/automations/a2', body: undefined },
      { method: 'PATCH', path: '/api/automations/a2', body: { session_ttl_seconds: null } },
      { method: 'DELETE', path: '/api/automations/a2', body: undefined },
      { method: 'POST', path: '/api/automations/a2/run', body: undefined },
      { method: 'GET', path: '/api/automations/a2/runs?limit=20', body: undefined },
      { method: 'POST', path: '/api/automations/preview', body: { schedule } },
    ]);
  });

  it('exposes the 400 error code and message', async () => {
    const { transport } = mockTransport([{ status: 400, body: { error: 'invalid_schedule', message: 'Bad cron' } }]);
    const error = await new ApiClient(SERVER, transport).createAutomation({ name: 'n', project_id: 'p', prompt: 'x', schedule: { type: 'once', at: 'x' } }).catch((e: unknown) => e);
    expect(error).toBeInstanceOf(ApiError);
    expect(error).toMatchObject({ status: 400, code: 'invalid_schedule', detail: 'Bad cron', message: '400 Bad cron' });
  });

  it('surfaces 405 from a daemon without the feature', async () => {
    const { transport } = mockTransport([{ status: 405 }]);
    const error = await new ApiClient(SERVER, transport).listAutomations().catch((e: unknown) => e);
    expect(error).toMatchObject({ status: 405 });
  });
});

describe('ApiClient mention catalogs', () => {
  it('scopes skills and agents to the session (works over any transport)', async () => {
    const { transport, calls } = mockTransport([
      { status: 200, body: [{ name: 'automations', description: 'd', source: 'builtin' }] },
      { status: 200, body: [{ name: 'planner', description: 'p', source: 'user' }] },
    ]);
    const api = new ApiClient(SERVER, transport);
    expect((await api.listSkills('s 1'))[0]?.source).toBe('builtin');
    expect((await api.listAgents('s 1'))[0]?.name).toBe('planner');
    expect(calls.map((c) => `${c.method} ${c.path}`)).toEqual(['GET /api/skills?session_id=s%201', 'GET /api/agents?session_id=s%201']);
  });
});
