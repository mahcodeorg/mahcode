// What the progress card knows about a running summary (compaction, handoff,
// engine migration): a stage and a word count, never the text itself.

import type { ModelRetry, SummaryProgressSnapshot } from '../api/types';

export interface SummaryProgress {
  /** Words of the summary written so far. */
  words: number;
  /** Summary text has started to arrive. */
  writing: boolean;
  /** The model's reasoning has started to arrive. */
  thinking: boolean;
  /** Set while a failed request waits to be repeated. */
  retry?: ModelRetry | null;
  /** Set while the request waits for a free slot. */
  queued?: boolean;
  /** The last counted chunk ended inside a word. */
  midWord?: boolean;
}

export const EMPTY_PROGRESS: SummaryProgress = { words: 0, writing: false, thinking: false };

/** `finishing` is only known to the client that started a handoff. */
export type SummaryStage = 'waiting' | 'reading' | 'thinking' | 'writing' | 'finishing';

export function summaryStage(progress: SummaryProgress | null | undefined): SummaryStage {
  if (progress?.queued) return 'waiting';
  if (progress?.writing) return 'writing';
  return progress?.thinking ? 'thinking' : 'reading';
}

/**
 * Apply one chunk of output. It ends any retry or wait notice. `words` is the
 * daemon's running total; without one the chunk is counted here.
 */
export function addOutput(
  progress: SummaryProgress | null | undefined,
  delta: string,
  thinking: boolean,
  words?: number,
): SummaryProgress {
  const { retry: _retry, queued: _queued, ...current } = progress ?? EMPTY_PROGRESS;
  if (thinking) return { ...current, thinking: true, words: words ?? current.words };
  if (words !== undefined) return { ...current, writing: true, words };
  const chunks = delta.split(/\s+/).filter(Boolean).length;
  const joined = current.midWord && /^\S/.test(delta) ? 1 : 0;
  return { ...current, writing: true, words: current.words + chunks - joined, midWord: /\S$/.test(delta) };
}

export function progressFromSnapshot(snapshot: SummaryProgressSnapshot): SummaryProgress {
  const { words, writing, thinking, queued, retry } = snapshot;
  return { words, writing, thinking, queued, retry: retry ?? null };
}
