import { describe, expect, it } from 'vitest';
import { addOutput, EMPTY_PROGRESS, progressFromSnapshot, summaryStage } from './summaryProgress';

describe('summaryStage', () => {
  it('follows what the events showed', () => {
    expect(summaryStage(null)).toBe('reading');
    expect(summaryStage({ ...EMPTY_PROGRESS, thinking: true })).toBe('thinking');
    expect(summaryStage({ ...EMPTY_PROGRESS, thinking: true, writing: true })).toBe('writing');
    expect(summaryStage({ ...EMPTY_PROGRESS, writing: true, queued: true })).toBe('waiting');
  });
});

describe('addOutput', () => {
  it('counts words across chunk boundaries', () => {
    const progress = ['one tw', 'o three ', 'four'].reduce(
      (p, delta) => addOutput(p, delta, false),
      EMPTY_PROGRESS,
    );
    expect(progress.words).toBe(4);
  });

  it('prefers the daemon total and drops the retry notice', () => {
    const retry = { attempt: 1, max_retries: 3, retry_in_seconds: 2, error: 'x' };
    const progress = addOutput({ ...EMPTY_PROGRESS, retry, queued: true }, 'a', false, 12);
    expect(progress).toEqual({ words: 12, writing: true, thinking: false });
  });

  it('does not count reasoning', () => {
    expect(addOutput(EMPTY_PROGRESS, 'let me see', true)).toMatchObject({ words: 0, thinking: true });
  });
});

describe('progressFromSnapshot', () => {
  it('keeps the stage and the count', () => {
    const progress = progressFromSnapshot({ words: 40, writing: true, thinking: false, queued: false });
    expect(summaryStage(progress)).toBe('writing');
    expect(progress.words).toBe(40);
  });
});
