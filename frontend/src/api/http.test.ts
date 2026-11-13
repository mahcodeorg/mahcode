import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { getAuthState, resetAuthStates, clearTokenRejected } from '../store/authState';
import { ApiClient, ApiError } from './http';

const NOW = Date.UTC(2026, 10, 12, 12, 0, 0);
const SERVER = { id: 'srv', baseUrl: 'http://127.0.0.1:4040', token: 'tok' };

function json(status: number, body: unknown, headers: Record<string, string> = {}): Response {
  return new Response(JSON.stringify(body), { status, headers: { 'Content-Type': 'application/json', ...headers } });
}

async function failure(promise: Promise<unknown>): Promise<ApiError> {
  try {
    await promise;
  } catch (error) {
    expect(error).toBeInstanceOf(ApiError);
    return error as ApiError;
  }
  throw new Error('expected the request to fail');
}

let fetchMock: ReturnType<typeof vi.fn>;

beforeEach(() => {
  vi.useFakeTimers();
  vi.setSystemTime(NOW);
  fetchMock = vi.fn();
  vi.stubGlobal('fetch', fetchMock);
});

afterEach(() => {
  vi.useRealTimers();
  vi.unstubAllGlobals();
  resetAuthStates();
});

describe('ApiClient auth failures', () => {
  it('maps 401 to a terminal token_rejected state and stops sending', async () => {
    fetchMock.mockResolvedValue(json(401, { error: 'unauthorized' }));
    const api = new ApiClient(SERVER);

    const error = await failure(api.listSessions());
    expect(error.status).toBe(401);
    expect(error.message).toMatch(/Token rejected/);
    expect(getAuthState('srv').kind).toBe('token_rejected');

    const again = await failure(api.health());
    expect(again.status).toBe(401);
    expect(fetchMock).toHaveBeenCalledTimes(1);
  });

  it('sends again once the rejected state is cleared (token updated)', async () => {
    fetchMock.mockResolvedValueOnce(json(401, { error: 'unauthorized' }));
    await failure(new ApiClient(SERVER).health());
    clearTokenRejected('srv');
    fetchMock.mockResolvedValueOnce(json(200, { version: '1.0.0' }));
    await expect(new ApiClient({ ...SERVER, token: 'new' }).health()).resolves.toEqual({ version: '1.0.0' });
    expect(fetchMock).toHaveBeenCalledTimes(2);
  });

  it('maps 429 with Retry-After seconds to a throttle and fails fast until it expires', async () => {
    fetchMock.mockResolvedValueOnce(json(429, { error: 'too_many_auth_failures' }, { 'Retry-After': '120' }));
    const api = new ApiClient(SERVER);

    const error = await failure(api.health());
    expect(error.status).toBe(429);
    expect(error.message).toBe('Too many failed attempts — retry in 2 min');
    expect(getAuthState('srv')).toEqual({ kind: 'throttled', until: NOW + 120_000 });

    vi.setSystemTime(NOW + 119_000);
    const blocked = await failure(api.listProjects());
    expect(blocked.status).toBe(429);
    expect(fetchMock).toHaveBeenCalledTimes(1);

    vi.setSystemTime(NOW + 120_000);
    fetchMock.mockResolvedValueOnce(json(200, []));
    await expect(api.listProjects()).resolves.toEqual([]);
    expect(fetchMock).toHaveBeenCalledTimes(2);
  });

  it('reads an HTTP-date Retry-After and defaults to 300 s without one', async () => {
    const at = new Date(NOW + 45_000).toUTCString();
    fetchMock.mockResolvedValueOnce(json(429, {}, { 'Retry-After': at }));
    await failure(new ApiClient(SERVER).health());
    expect(getAuthState('srv')).toEqual({ kind: 'throttled', until: NOW + 45_000 });

    fetchMock.mockResolvedValueOnce(json(429, {}));
    await failure(new ApiClient({ baseUrl: 'http://127.0.0.1:5050' }).health());
    expect(getAuthState('http://127.0.0.1:5050')).toEqual({ kind: 'throttled', until: NOW + 300_000 });
  });

  it('keeps other errors non-terminal', async () => {
    fetchMock.mockResolvedValueOnce(json(500, { message: 'boom' }));
    const error = await failure(new ApiClient(SERVER).health());
    expect(error.status).toBe(500);
    expect(getAuthState('srv').kind).toBe('ok');

    fetchMock.mockRejectedValueOnce(new TypeError('Failed to fetch'));
    expect((await failure(new ApiClient(SERVER).health())).status).toBe(0);
    expect(getAuthState('srv').kind).toBe('ok');
  });
});

describe('ApiClient attachments', () => {
  it('uploads JSON {data, mime_type} and downloads image bytes as a Blob', async () => {
    const record = { name: 'a.png', path: '/d/attachments/s/a.png', mime_type: 'image/png', size: 3 };
    fetchMock.mockResolvedValueOnce(json(201, record));
    const api = new ApiClient(SERVER);
    await expect(api.uploadAttachment('s', { data: 'AAAA', mime_type: 'image/png' })).resolves.toEqual(record);
    const [url, init] = fetchMock.mock.calls[0]!;
    expect(url).toBe('http://127.0.0.1:4040/api/sessions/s/attachments');
    expect(init.method).toBe('POST');
    expect(JSON.parse(init.body)).toEqual({ data: 'AAAA', mime_type: 'image/png' });

    fetchMock.mockResolvedValueOnce(new Response(new Uint8Array([1, 2, 3]), { status: 200, headers: { 'Content-Type': 'image/png' } }));
    const blob = await api.getAttachment('s', 'a.png');
    expect(blob.type).toBe('image/png');
    expect(new Uint8Array(await blob.arrayBuffer())).toEqual(new Uint8Array([1, 2, 3]));
    expect(fetchMock.mock.calls[1]![0]).toBe('http://127.0.0.1:4040/api/sessions/s/attachments/a.png');
  });
});
