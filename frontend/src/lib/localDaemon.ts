// Finding the mahcode on this computer when no server is saved yet.

import { isCapacitorNative } from './platform';

export const LOOPBACK_URL = 'http://127.0.0.1:4040';
const PROBE_TIMEOUT_MS = 2000;
/** Seconds between checks while nothing answers; the last one repeats. */
export const RETRY_SECONDS = [2, 3, 5, 8, 10];

/**
 * - `ok`: a mahcode this app can use.
 * - `token`: a mahcode that wants a token.
 * - `refused`: something listens, but this app cannot use it.
 * - `absent`: nothing answers.
 */
export type Probe =
  | { kind: 'ok'; baseUrl: string; version: string }
  | { kind: 'token'; baseUrl: string }
  | { kind: 'refused'; baseUrl: string }
  | { kind: 'absent' };

interface Page {
  protocol: string;
  origin: string;
}

/** The page's own origin when it may be a mahcode, then the loopback default. */
export function probeCandidates(page: Page | undefined, native = isCapacitorNative()): string[] {
  const own = page && !native && (page.protocol === 'http:' || page.protocol === 'https:') ? page.origin : null;
  return own && own !== LOOPBACK_URL ? [own, LOOPBACK_URL] : [LOOPBACK_URL];
}

async function fetchWithin(url: string, init: RequestInit): Promise<Response> {
  const abort = new AbortController();
  const timer = setTimeout(() => abort.abort(), PROBE_TIMEOUT_MS);
  try {
    return await fetch(url, { ...init, cache: 'no-store', signal: abort.signal });
  } finally {
    clearTimeout(timer);
  }
}

async function probeOne(baseUrl: string, isLoopbackDefault: boolean): Promise<Probe> {
  const url = `${baseUrl}/api/health`;
  // Only the loopback default is known to be meant for mahcode: a page's own
  // origin may be any web server.
  const other: Probe = isLoopbackDefault ? { kind: 'refused', baseUrl } : { kind: 'absent' };
  try {
    const response = await fetchWithin(url, {});
    if (response.status === 401) return { kind: 'token', baseUrl };
    if (response.status === 429) return { kind: 'absent' };
    if (!response.ok) return other;
    const body = (await response.json().catch(() => null)) as { status?: unknown; version?: unknown } | null;
    return body && typeof body.status === 'string' && typeof body.version === 'string'
      ? { kind: 'ok', baseUrl, version: body.version }
      : other;
  } catch {
    if (!isLoopbackDefault) return { kind: 'absent' };
    // A server that refuses this origin looks like a network error. An opaque
    // request still succeeds against it, and fails when nothing listens.
    try {
      await fetchWithin(url, { mode: 'no-cors' });
      return { kind: 'refused', baseUrl };
    } catch {
      return { kind: 'absent' };
    }
  }
}

/** The first usable candidate, else the most telling failure. */
export async function probeLocal(candidates: string[]): Promise<Probe> {
  let problem: Probe = { kind: 'absent' };
  for (const baseUrl of candidates) {
    const result = await probeOne(baseUrl, baseUrl === LOOPBACK_URL);
    if (result.kind === 'ok') return result;
    if (problem.kind === 'absent') problem = result;
  }
  return problem;
}

/** Name for the saved entry of a server found by probing. */
export function localServerName(baseUrl: string): string {
  try {
    const host = new URL(baseUrl).hostname;
    return host === '127.0.0.1' || host === 'localhost' || host === '[::1]' ? 'Local' : host;
  } catch {
    return 'Local';
  }
}

export type DeviceKind = 'computer' | 'phone' | 'windows';

export function deviceKind(
  userAgent = navigator.userAgent,
  touchPoints = navigator.maxTouchPoints,
  native = isCapacitorNative(),
): DeviceKind {
  // An iPad asks for desktop sites with a Macintosh user agent.
  if (native || /Android|iPhone|iPad|iPod/.test(userAgent) || (/Macintosh/.test(userAgent) && touchPoints > 1)) {
    return 'phone';
  }
  return /Windows/.test(userAgent) ? 'windows' : 'computer';
}
