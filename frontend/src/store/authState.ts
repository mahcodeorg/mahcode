// In-memory auth health per server: whether the daemon rejected our token or
// throttled this client after repeated failures.
//
// The daemon counts failed bearer auth per client IP (10 failures / 60 s) and
// then answers *every* request from that IP with `429` + `Retry-After` — even
// requests with a valid token. A client that keeps retrying a stale token
// therefore locks out every device behind the same home IP. Both the HTTP and
// the WebSocket clients consult this store before talking to a server.
//
// Nothing here is persisted and no secrets are stored: only a flag and a
// timestamp keyed by server id (or base URL when no id is known).

export type AuthState =
  | { kind: 'ok' }
  | { kind: 'token_rejected' }
  | { kind: 'throttled'; until: number };

/** Default lockout when `Retry-After` is missing or unparseable (seconds). */
export const DEFAULT_RETRY_AFTER_S = 300;

const OK: AuthState = { kind: 'ok' };
const states = new Map<string, AuthState>();
const listeners = new Set<() => void>();
let version = 0;

function emit(): void {
  version += 1;
  for (const listener of listeners) listener();
}

/** Store key for a server: its id when known, otherwise its base URL. */
export function authKey(server: { id?: string; baseUrl: string }): string {
  return server.id ?? server.baseUrl;
}

/** Current state; an expired throttle reads as `ok`. */
export function getAuthState(key: string, now = Date.now()): AuthState {
  const state = states.get(key);
  if (!state) return OK;
  if (state.kind === 'throttled' && state.until <= now) return OK;
  return state;
}

export function markTokenRejected(key: string): void {
  const current = states.get(key);
  if (current?.kind === 'token_rejected') return;
  states.set(key, { kind: 'token_rejected' });
  emit();
}

export function markThrottled(key: string, until: number): void {
  const current = states.get(key);
  if (current?.kind === 'throttled' && current.until >= until) return;
  states.set(key, { kind: 'throttled', until });
  emit();
}

/**
 * Forget a rejected token (the user saved a new one or explicitly retries).
 * A throttle is kept: it is enforced per IP by the daemon and a new token
 * cannot lift it before `Retry-After` expires.
 */
export function clearTokenRejected(key: string): void {
  if (states.get(key)?.kind !== 'token_rejected') return;
  states.delete(key);
  emit();
}

/** True while any server is throttled (drives countdown re-renders). */
export function anyThrottled(now = Date.now()): boolean {
  for (const state of states.values()) if (state.kind === 'throttled' && state.until > now) return true;
  return false;
}

/** Monotonic change counter (a stable `useSyncExternalStore` snapshot). */
export function getAuthVersion(): number {
  return version;
}

export function subscribeAuthState(listener: () => void): () => void {
  listeners.add(listener);
  return () => listeners.delete(listener);
}

/** Test helper: drop all state. */
export function resetAuthStates(): void {
  states.clear();
  emit();
}

/**
 * Absolute expiry for a `Retry-After` header: delta-seconds or an HTTP-date.
 * Missing, malformed, or non-future values fall back to the default lockout.
 */
export function parseRetryAfter(header: string | null | undefined, now = Date.now()): number {
  const fallback = now + DEFAULT_RETRY_AFTER_S * 1000;
  const value = header?.trim();
  if (!value) return fallback;
  if (/^\d+$/.test(value)) {
    const seconds = Number(value);
    return seconds > 0 ? now + seconds * 1000 : fallback;
  }
  const date = Date.parse(value);
  return Number.isNaN(date) || date <= now ? fallback : date;
}

/** "retry in N min" / "retry in N s" for the remaining throttle time. */
export function formatRetryIn(until: number, now = Date.now()): string {
  const seconds = Math.max(0, Math.ceil((until - now) / 1000));
  if (seconds < 60) return `retry in ${seconds} s`;
  return `retry in ${Math.ceil(seconds / 60)} min`;
}

export const TOKEN_REJECTED_MESSAGE = 'Token rejected — update the token';

/** Relay servers: the daemon or relay refused this device (close 4401/4403). */
export const RELAY_REVOKED_MESSAGE = "This device's access was revoked. Pair again.";

export function throttledMessage(until: number, now = Date.now()): string {
  return `Too many failed attempts — ${formatRetryIn(until, now)}`;
}
