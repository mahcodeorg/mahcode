import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { resetAuthStates } from '../store/authState';
import { ApiClient, ApiError } from './http';

const SERVER = { id: 'srv-processes', baseUrl: 'http://127.0.0.1:4040', token: 'tok' };
const json = (status: number, body: unknown) => new Response(JSON.stringify(body), { status, headers: { 'Content-Type': 'application/json' } });

let fetchMock: ReturnType<typeof vi.fn>;
beforeEach(() => {
  fetchMock = vi.fn();
  vi.stubGlobal('fetch', fetchMock);
});
afterEach(() => {
  vi.unstubAllGlobals();
  resetAuthStates();
});

const call = (i = 0) => {
  const [url, init] = fetchMock.mock.calls[i] as [string, RequestInit];
  return { url: String(url), method: init?.method };
};

describe('ApiClient background processes', () => {
  it('lists session processes, reads a log tail and kills', async () => {
    const api = new ApiClient(SERVER);
    fetchMock.mockResolvedValueOnce(json(200, [{ id: 'bp_1' }]));
    expect(await api.listSessionProcesses('s 1')).toEqual([{ id: 'bp_1' }]);
    expect(call(0)).toEqual({ url: 'http://127.0.0.1:4040/api/sessions/s%201/processes', method: 'GET' });

    fetchMock.mockResolvedValueOnce(json(200, { text: 'hi', truncated: false }));
    expect(await api.getProcessLog('bp_1')).toEqual({ text: 'hi', truncated: false });
    expect(call(1)).toEqual({ url: 'http://127.0.0.1:4040/api/processes/bp_1/log?tail_bytes=65536', method: 'GET' });

    fetchMock.mockResolvedValueOnce(json(200, { id: 'bp_1', status: 'killed' }));
    expect(await api.killProcess('bp_1')).toEqual({ id: 'bp_1', status: 'killed' });
    expect(call(2)).toEqual({ url: 'http://127.0.0.1:4040/api/processes/bp_1/kill', method: 'POST' });
  });

  it('surfaces a 409 kill error with its message', async () => {
    fetchMock.mockResolvedValueOnce(json(409, { error: 'process bp_1 is not killable' }));
    const error = await new ApiClient(SERVER).killProcess('bp_1').catch((e: unknown) => e);
    expect(error).toBeInstanceOf(ApiError);
    expect((error as ApiError).status).toBe(409);
    expect((error as ApiError).code).toBe('process bp_1 is not killable');
  });
});
