import { afterEach, describe, expect, it, vi } from 'vitest';
import { LOOPBACK_URL, deviceKind, localServerName, probeCandidates, probeLocal } from './localDaemon';

const PAGE = 'http://192.168.1.5:4471';
const health = () => new Response(JSON.stringify({ status: 'ok', version: '1.2.3' }), { status: 200 });

function serve(handler: (url: string, init?: RequestInit) => Response | Promise<Response>) {
  const fetch = vi.fn(async (url: string, init?: RequestInit) => handler(url, init));
  vi.stubGlobal('fetch', fetch);
  return fetch;
}

afterEach(() => vi.unstubAllGlobals());

describe('probeCandidates', () => {
  it('tries the page origin before the loopback default', () => {
    expect(probeCandidates({ protocol: 'http:', origin: PAGE }, false)).toEqual([PAGE, LOOPBACK_URL]);
    expect(probeCandidates({ protocol: 'http:', origin: LOOPBACK_URL }, false)).toEqual([LOOPBACK_URL]);
  });

  it('ignores the origin of the desktop and phone apps', () => {
    expect(probeCandidates({ protocol: 'mahcode-app:', origin: 'mahcode-app://app' }, false)).toEqual([LOOPBACK_URL]);
    expect(probeCandidates({ protocol: 'https:', origin: 'https://localhost' }, true)).toEqual([LOOPBACK_URL]);
  });
});

describe('probeLocal', () => {
  it('takes the page origin when it is a mahcode', async () => {
    const fetch = serve(health);
    expect(await probeLocal([PAGE, LOOPBACK_URL])).toEqual({ kind: 'ok', baseUrl: PAGE, version: '1.2.3' });
    expect(fetch).toHaveBeenCalledTimes(1);
  });

  it('passes over a page origin that is some other web server', async () => {
    serve((url) => (url.startsWith(PAGE) ? new Response('<html></html>', { status: 200 }) : health()));
    expect(await probeLocal([PAGE, LOOPBACK_URL])).toMatchObject({ kind: 'ok', baseUrl: LOOPBACK_URL });
  });

  it('says when a token is wanted', async () => {
    serve(() => new Response('', { status: 401 }));
    expect(await probeLocal([LOOPBACK_URL])).toEqual({ kind: 'token', baseUrl: LOOPBACK_URL });
  });

  it('treats HTTP 429 as transient/retryable instead of requesting a token', async () => {
    serve(() => new Response('', { status: 429 }));
    expect(await probeLocal([LOOPBACK_URL])).toEqual({ kind: 'absent' });
  });

  it('tells a server that refuses this app from no server at all', async () => {
    serve((_url, init) => {
      if (init?.mode === 'no-cors') return new Response('', { status: 200 });
      throw new TypeError('blocked');
    });
    expect(await probeLocal([LOOPBACK_URL])).toEqual({ kind: 'refused', baseUrl: LOOPBACK_URL });
    serve(() => {
      throw new TypeError('connection refused');
    });
    expect(await probeLocal([LOOPBACK_URL])).toEqual({ kind: 'absent' });
  });
});

describe('device and name', () => {
  it('sorts devices into phone, Windows and computer', () => {
    expect(deviceKind('Mozilla/5.0 (iPhone)', 5, false)).toBe('phone');
    expect(deviceKind('Mozilla/5.0 (Macintosh)', 5, false)).toBe('phone');
    expect(deviceKind('Mozilla/5.0 (Macintosh)', 0, false)).toBe('computer');
    expect(deviceKind('Mozilla/5.0 (Windows NT 10.0)', 0, false)).toBe('windows');
    expect(deviceKind('anything', 0, true)).toBe('phone');
  });

  it('calls a loopback server Local', () => {
    expect(localServerName(LOOPBACK_URL)).toBe('Local');
    expect(localServerName('http://localhost:4471')).toBe('Local');
    expect(localServerName(PAGE)).toBe('192.168.1.5');
  });
});
