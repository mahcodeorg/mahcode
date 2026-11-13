import { describe, expect, it } from 'vitest';
import { ApiError } from '../api/errors';
import type { ProbeResult } from '../components/layout/sidebar/serverTabModel';
import { ProbeScheduler } from './probeScheduler';
import { isProbeable, probeResultOf } from './useServerProbes';

/** Manual clock + timer queue; `advance` fires due timers in order. */
function harness(results: Record<string, ProbeResult> = {}) {
  let now = 0;
  let timers: { at: number; fn: () => void; id: number }[] = [];
  let nextId = 1;
  const calls: string[] = [];
  const seen: [string, ProbeResult][] = [];
  const blocked = new Set<string>();
  const scheduler = new ProbeScheduler({
    now: () => now,
    setTimer: (fn, ms) => {
      const id = nextId++;
      timers.push({ at: now + ms, fn, id });
      return id;
    },
    clearTimer: (id) => {
      timers = timers.filter((t) => t.id !== id);
    },
    isBlocked: (id) => blocked.has(id),
    probe: async (id) => {
      calls.push(id);
      const result = results[id] ?? 'ok';
      if (result === 'rejected') blocked.add(id); // the ApiClient marks the auth store
      return result;
    },
    onResult: (id, result) => seen.push([id, result]),
  });
  const flush = () => new Promise((resolve) => setTimeout(resolve, 0));
  const advance = async (ms: number) => {
    const end = now + ms;
    for (;;) {
      const due = timers.filter((t) => t.at <= end).sort((a, b) => a.at - b.at)[0];
      if (!due) break;
      timers = timers.filter((t) => t !== due);
      now = due.at;
      due.fn();
      await flush();
    }
    now = end;
  };
  return { scheduler, calls, seen, blocked, advance, flush, pending: () => timers.length };
}

describe('ProbeScheduler', () => {
  it('probes each target at once, then at most every 30 s', async () => {
    const h = harness();
    h.scheduler.setTargets(['a', 'b']);
    h.scheduler.start();
    await h.flush();
    expect(h.calls).toEqual(['a', 'b']);
    expect(h.seen).toEqual([
      ['a', 'ok'],
      ['b', 'ok'],
    ]);
    await h.advance(29_999);
    expect(h.calls).toHaveLength(2);
    await h.advance(1);
    expect(h.calls).toEqual(['a', 'b', 'a', 'b']);
  });

  it('re-setting targets does not re-probe a server early', async () => {
    const h = harness();
    h.scheduler.setTargets(['a']);
    h.scheduler.start();
    await h.flush();
    await h.advance(5_000);
    h.scheduler.setTargets(['a', 'b']);
    await h.flush();
    expect(h.calls).toEqual(['a', 'b']);
  });

  it('pauses while hidden and catches up when visible again', async () => {
    const h = harness();
    h.scheduler.setTargets(['a']);
    h.scheduler.start();
    await h.flush();
    h.scheduler.setHidden(true);
    expect(h.pending()).toBe(0);
    await h.advance(120_000);
    expect(h.calls).toEqual(['a']);
    h.scheduler.setHidden(false);
    await h.flush();
    expect(h.calls).toEqual(['a', 'a']);
  });

  it('does not start probing while hidden', async () => {
    const h = harness();
    h.scheduler.setHidden(true);
    h.scheduler.setTargets(['a']);
    h.scheduler.start();
    await h.advance(60_000);
    expect(h.calls).toEqual([]);
  });

  it('stops probing a server after a 401/429 and skips blocked ones', async () => {
    const h = harness({ a: 'rejected' });
    h.blocked.add('c');
    h.scheduler.setTargets(['a', 'b', 'c']);
    h.scheduler.start();
    await h.flush();
    await h.advance(300_000);
    expect(h.calls.filter((id) => id === 'a')).toHaveLength(1);
    expect(h.calls.filter((id) => id === 'b')).toHaveLength(11);
    expect(h.calls).not.toContain('c');
    expect(h.seen[0]).toEqual(['a', 'rejected']);
  });

  it('stop() cancels the timer and drops late results', async () => {
    const h = harness();
    h.scheduler.setTargets(['a']);
    h.scheduler.start();
    h.scheduler.stop();
    await h.flush();
    expect(h.pending()).toBe(0);
    expect(h.seen).toEqual([]);
  });

  it('arms no timer without targets', () => {
    const h = harness();
    h.scheduler.start();
    expect(h.pending()).toBe(0);
  });
});

describe('probe helpers', () => {
  it('maps auth failures to rejected and everything else to unreachable', () => {
    expect(probeResultOf(new ApiError('x', 401))).toBe('rejected');
    expect(probeResultOf(new ApiError('x', 429))).toBe('rejected');
    expect(probeResultOf(new ApiError('x', 0))).toBe('unreachable');
    expect(probeResultOf(new Error('boom'))).toBe('unreachable');
  });

  it('never probes relay servers or servers missing their token', () => {
    expect(isProbeable({ id: 'a', name: 'a', baseUrl: 'http://a' })).toBe(true);
    expect(isProbeable({ id: 'a', name: 'a', baseUrl: 'http://a', hasToken: true })).toBe(false);
    expect(isProbeable({ id: 'a', name: 'a', baseUrl: 'http://a', hasToken: true, token: 't' })).toBe(true);
    expect(isProbeable({ id: 'r', name: 'r', baseUrl: 'wss://r', kind: 'relay' })).toBe(false);
  });
});
