import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { resetAuthStates } from '../store/authState';
import { ApiClient, ApiError } from './http';

const SERVER = { id: 'srv-projects', baseUrl: 'http://127.0.0.1:4040', token: 'tok' };
let fetchMock: ReturnType<typeof vi.fn>;

beforeEach(() => {
  fetchMock = vi.fn();
  vi.stubGlobal('fetch', fetchMock);
});

afterEach(() => {
  vi.unstubAllGlobals();
  resetAuthStates();
});

describe('ApiClient.deleteProject', () => {
  it('sends DELETE /api/projects/{id} and returns the deleted sessions', async () => {
    fetchMock.mockResolvedValue(
      new Response(JSON.stringify({ id: 'p/1', deleted_sessions: ['s1'] }), { status: 200, headers: { 'Content-Type': 'application/json' } }),
    );
    const result = await new ApiClient(SERVER).deleteProject('p/1');
    expect(result).toEqual({ id: 'p/1', deleted_sessions: ['s1'] });
    const [url, init] = fetchMock.mock.calls[0] as [string, RequestInit];
    expect(url).toBe('http://127.0.0.1:4040/api/projects/p%2F1');
    expect(init.method).toBe('DELETE');
  });

  it('surfaces a busy conflict as a 409 ApiError', async () => {
    fetchMock.mockResolvedValue(new Response(JSON.stringify({ error: 'session is running' }), { status: 409 }));
    const error = await new ApiClient(SERVER).deleteProject('p1').catch((e: unknown) => e);
    expect(error).toBeInstanceOf(ApiError);
    expect((error as ApiError).status).toBe(409);
  });
});
