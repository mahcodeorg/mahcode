import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { ContinuousDictation, FINAL_WAIT_MS, GRACE_MS, POLL_MS, joinSegments, type SpeechEngine } from './continuousDictation';

function setup() {
  let listening = false;
  const engine = {
    start: vi.fn(async () => {
      listening = true;
    }),
    stop: vi.fn(() => {
      listening = false;
    }),
    isListening: vi.fn(async () => listening),
  } satisfies SpeechEngine;
  const cb = { onText: vi.fn(), onHearing: vi.fn(), onError: vi.fn(), onEnd: vi.fn() };
  const ctl = new ContinuousDictation(engine, cb);
  return { engine, cb, ctl, drop: () => (listening = false) };
}

describe('joinSegments', () => {
  it('joins with one space and skips empty parts', () => {
    expect(joinSegments('hello', 'world')).toBe('hello world');
    expect(joinSegments(' hello ', '')).toBe('hello');
    expect(joinSegments('', ' world')).toBe('world');
  });
});

describe('ContinuousDictation', () => {
  beforeEach(() => vi.useFakeTimers());
  afterEach(() => vi.useRealTimers());

  it('keeps listening across a pause and joins the segments', async () => {
    const { engine, cb, ctl } = setup();
    ctl.begin();
    await vi.advanceTimersByTimeAsync(0);
    expect(engine.start).toHaveBeenCalledTimes(1);
    ctl.partial('first thought');
    ctl.hearing(false); // the recognizer ended the segment at a pause
    ctl.partial('first thought.'); // its final result
    await vi.advanceTimersByTimeAsync(0);
    expect(engine.start).toHaveBeenCalledTimes(2);
    ctl.partial('second one');
    expect(cb.onText).toHaveBeenLastCalledWith('first thought. second one');
    expect(cb.onEnd).not.toHaveBeenCalled();
  });

  it('restarts when the engine dies silently (no event, found by polling)', async () => {
    const { engine, ctl, drop } = setup();
    ctl.begin();
    await vi.advanceTimersByTimeAsync(GRACE_MS + POLL_MS);
    expect(engine.start).toHaveBeenCalledTimes(1);
    drop();
    await vi.advanceTimersByTimeAsync(POLL_MS + FINAL_WAIT_MS);
    expect(engine.start).toHaveBeenCalledTimes(2);
  });

  it('stop keeps the final result and ends', async () => {
    const { engine, cb, ctl } = setup();
    ctl.begin();
    ctl.partial('almost');
    ctl.stop();
    expect(engine.stop).toHaveBeenCalled();
    ctl.partial('almost done');
    expect(cb.onText).toHaveBeenLastCalledWith('almost done');
    expect(cb.onEnd).toHaveBeenCalledTimes(1);
    await vi.advanceTimersByTimeAsync(FINAL_WAIT_MS * 3);
    expect(engine.start).toHaveBeenCalledTimes(1);
  });

  it('stop ends after a short wait when no final result arrives', async () => {
    const { cb, ctl } = setup();
    ctl.begin();
    ctl.stop();
    expect(cb.onEnd).not.toHaveBeenCalled();
    await vi.advanceTimersByTimeAsync(FINAL_WAIT_MS);
    expect(cb.onEnd).toHaveBeenCalledTimes(1);
  });

  it('cancel ends at once and ignores late results', async () => {
    const { cb, ctl } = setup();
    ctl.begin();
    ctl.cancel();
    expect(cb.onEnd).toHaveBeenCalledTimes(1);
    ctl.partial('late');
    expect(cb.onText).not.toHaveBeenCalled();
  });

  it('gives up with an error when the engine keeps failing fast', async () => {
    const { engine, cb, ctl } = setup();
    ctl.begin();
    for (let i = 0; i < 5; i++) {
      await vi.advanceTimersByTimeAsync(0);
      ctl.hearing(false);
      await vi.advanceTimersByTimeAsync(FINAL_WAIT_MS);
    }
    expect(cb.onError).toHaveBeenCalledTimes(1);
    expect(cb.onEnd).toHaveBeenCalledTimes(1);
    expect(engine.start).toHaveBeenCalledTimes(5);
  });

  it('a start that rejects ends the dictation with its message', async () => {
    const { engine, cb, ctl } = setup();
    engine.start.mockRejectedValueOnce(new Error('busy'));
    ctl.begin();
    await vi.advanceTimersByTimeAsync(0);
    expect(cb.onError).toHaveBeenCalledWith('busy');
    expect(cb.onEnd).toHaveBeenCalledTimes(1);
  });
});
