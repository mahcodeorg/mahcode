import { afterEach, describe, expect, it } from 'vitest';
import {
  DEFAULT_RETRY_AFTER_S,
  anyThrottled,
  authKey,
  clearTokenRejected,
  formatRetryIn,
  getAuthState,
  markThrottled,
  markTokenRejected,
  parseRetryAfter,
  resetAuthStates,
  subscribeAuthState,
} from './authState';

const NOW = Date.UTC(2026, 10, 12, 12, 0, 0);

afterEach(() => resetAuthStates());

describe('parseRetryAfter', () => {
  it('reads delta-seconds', () => {
    expect(parseRetryAfter('120', NOW)).toBe(NOW + 120_000);
    expect(parseRetryAfter(' 7 ', NOW)).toBe(NOW + 7_000);
  });

  it('reads an HTTP-date', () => {
    const at = new Date(NOW + 90_000).toUTCString();
    expect(parseRetryAfter(at, NOW)).toBe(NOW + 90_000);
  });

  it('falls back to the default for missing, malformed, zero, or past values', () => {
    const fallback = NOW + DEFAULT_RETRY_AFTER_S * 1000;
    expect(parseRetryAfter(null, NOW)).toBe(fallback);
    expect(parseRetryAfter('', NOW)).toBe(fallback);
    expect(parseRetryAfter('soon', NOW)).toBe(fallback);
    expect(parseRetryAfter('-5', NOW)).toBe(fallback);
    expect(parseRetryAfter('0', NOW)).toBe(fallback);
    expect(parseRetryAfter(new Date(NOW - 1000).toUTCString(), NOW)).toBe(fallback);
  });
});

describe('auth state store', () => {
  it('keys by server id, falling back to the base URL', () => {
    expect(authKey({ id: 's1', baseUrl: 'http://x' })).toBe('s1');
    expect(authKey({ baseUrl: 'http://x' })).toBe('http://x');
  });

  it('expires a throttle once its time passes', () => {
    markThrottled('s', NOW + 60_000);
    expect(getAuthState('s', NOW)).toEqual({ kind: 'throttled', until: NOW + 60_000 });
    expect(anyThrottled(NOW)).toBe(true);
    expect(getAuthState('s', NOW + 60_000)).toEqual({ kind: 'ok' });
    expect(anyThrottled(NOW + 60_000)).toBe(false);
  });

  it('clears a rejected token but keeps a throttle', () => {
    markTokenRejected('a');
    markThrottled('b', NOW + 60_000);
    clearTokenRejected('a');
    clearTokenRejected('b');
    expect(getAuthState('a', NOW).kind).toBe('ok');
    expect(getAuthState('b', NOW).kind).toBe('throttled');
  });

  it('notifies subscribers only on real changes', () => {
    let calls = 0;
    const off = subscribeAuthState(() => (calls += 1));
    markTokenRejected('a');
    markTokenRejected('a');
    clearTokenRejected('a');
    clearTokenRejected('a');
    off();
    expect(calls).toBe(2);
  });
});

describe('formatRetryIn', () => {
  it('rounds up to minutes, or seconds under a minute', () => {
    expect(formatRetryIn(NOW + 300_000, NOW)).toBe('retry in 5 min');
    expect(formatRetryIn(NOW + 61_000, NOW)).toBe('retry in 2 min');
    expect(formatRetryIn(NOW + 12_500, NOW)).toBe('retry in 13 s');
  });
});
