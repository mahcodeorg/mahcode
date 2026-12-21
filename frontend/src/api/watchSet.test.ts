import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { WatchSet } from './watchSet';
import { WATCH_DEBOUNCE_MS, WATCH_MAX_SESSIONS } from './workspaces';

describe('WatchSet (§4.4)', () => {
  beforeEach(() => {
    vi.useFakeTimers();
  });
  afterEach(() => {
    vi.useRealTimers();
  });

  it('batches mounts and unmounts into one debounced flush and ref-counts duplicates', () => {
    const flushed: string[][] = [];
    const set = new WatchSet((ids) => flushed.push(ids));

    const offA1 = set.add('a');
    const offA2 = set.add('a');
    const offB = set.add('b');
    expect(flushed).toHaveLength(0);

    vi.advanceTimersByTime(WATCH_DEBOUNCE_MS);
    expect(flushed).toEqual([['a', 'b']]);

    // Removing one ref of 'a' does not trigger a flush while another ref remains.
    offA1();
    offA1(); // idempotent
    vi.advanceTimersByTime(WATCH_DEBOUNCE_MS);
    expect(flushed).toHaveLength(1);

    // Removing the last ref removes 'a'.
    offA2();
    vi.advanceTimersByTime(WATCH_DEBOUNCE_MS);
    expect(flushed).toEqual([['a', 'b'], ['b']]);

    offB();
    vi.advanceTimersByTime(WATCH_DEBOUNCE_MS);
    expect(flushed).toEqual([['a', 'b'], ['b'], []]);
  });

  it('caps snapshot at WATCH_MAX_SESSIONS', () => {
    const set = new WatchSet(() => {});
    for (let i = 0; i < WATCH_MAX_SESSIONS + 4; i++) {
      set.add(`s-${i}`);
    }
    expect(set.snapshot()).toHaveLength(WATCH_MAX_SESSIONS);
    expect(set.snapshot()[0]).toBe('s-4'); // oldest dropped, latest kept
    set.dispose();
  });

  it('keeps the most recently added ids (and the priority id) over the cap', () => {
    const set = new WatchSet(() => {});
    const total = WATCH_MAX_SESSIONS + 3;
    for (let i = 0; i < total; i++) set.add(`s${i}`);
    const snap = set.snapshot();
    expect(snap).toHaveLength(WATCH_MAX_SESSIONS);
    expect(snap).toContain(`s${total - 1}`);
    expect(snap).not.toContain('s0');
    const withPriority = set.snapshot('s0');
    expect(withPriority).toHaveLength(WATCH_MAX_SESSIONS);
    expect(withPriority).toContain('s0');
    expect(withPriority).toContain(`s${total - 1}`);
    set.dispose();
  });
});
