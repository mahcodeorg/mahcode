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

  it('allows up to 120s before timing out', async () => {
    vi.useFakeTimers();
    try {
      fetchMock.mockImplementation((_url: string, init: RequestInit) => {
        return new Promise((_resolve, reject) => {
          init.signal?.addEventListener('abort', () => reject(new DOMException('aborted', 'AbortError')));
        });
      });
      let settled = false;
      const promise = new ApiClient(SERVER).deleteProject('p1').catch((e: unknown) => {
        settled = true;
        return e;
      });
      await vi.advanceTimersByTimeAsync(119_999);
      expect(settled).toBe(false);
      await vi.advanceTimersByTimeAsync(1);
      const error = await promise;
      expect(settled).toBe(true);
      expect(error).toBeInstanceOf(ApiError);
      expect((error as ApiError).message).toContain('request timed out');
    } finally {
      vi.useRealTimers();
    }
  });
});

describe('ApiClient.listSessionMcp', () => {
  const ok = () => new Response('[]', { status: 200, headers: { 'Content-Type': 'application/json' } });

  it('reads cached statuses without the refresh flag by default', async () => {
    fetchMock.mockResolvedValue(ok());
    await new ApiClient(SERVER).listSessionMcp('s1');
    const [url, init] = fetchMock.mock.calls[0] as [string, RequestInit];
    expect(url).toBe('http://127.0.0.1:4040/api/sessions/s1/mcp');
    expect(init.method).toBe('GET');
  });

  it('asks for real discovery only when refresh is requested', async () => {
    fetchMock.mockResolvedValue(ok());
    await new ApiClient(SERVER).listSessionMcp('s1', 'refresh');
    expect((fetchMock.mock.calls[0] as [string])[0]).toBe('http://127.0.0.1:4040/api/sessions/s1/mcp?refresh=1');
  });

  it('sends auto=1 so the daemon discovers only without a fresh cache', async () => {
    fetchMock.mockResolvedValue(ok());
    await new ApiClient(SERVER).listSessionMcp('s1', 'auto');
    expect((fetchMock.mock.calls[0] as [string])[0]).toBe('http://127.0.0.1:4040/api/sessions/s1/mcp?auto=1');
  });
});
