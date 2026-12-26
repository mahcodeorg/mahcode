import type {
  CompactionLiveSnapshot,
  CompactionLiveStage,
  CompactionLiveStatus,
  SystemEvent,
} from '../../../api/types';

export const MAX_THINKING_BYTES = 64 * 1024;
export const MAX_OUTPUT_BYTES = 128 * 1024;

export const STAGE_BADGE: Record<CompactionLiveStage, string> = {
  waiting: 'Queued',
  reading: 'Reading',
  thinking: 'Thinking',
  writing: 'Writing',
};

export const STATUS_BADGE: Record<CompactionLiveStatus, string> = {
  running: 'Live',
  completed: 'Completed',
  failed: 'Failed',
  stopped: 'Stopped',
};

const utf8Encoder = new TextEncoder();

export function countWords(text: string): number {
  const trimmed = text.trim();
  return trimmed ? trimmed.split(/\s+/).length : 0;
}

export function approxKChars(chars: number): string {
  if (chars < 1000) return `${chars.toLocaleString()} chars`;
  return `~${Math.round(chars / 1000).toLocaleString()}k chars`;
}

export function appendCappedUtf8(
  current: string,
  delta: string,
  alreadyTruncated: boolean,
  maxBytes: number,
): { text: string; truncated: boolean } {
  if (alreadyTruncated) return { text: current, truncated: true };
  const currentBytes = utf8Encoder.encode(current).length;
  const remaining = Math.max(0, maxBytes - currentBytes);
  if (utf8Encoder.encode(delta).length <= remaining) {
    return { text: current + delta, truncated: false };
  }
  let used = 0;
  let prefix = '';
  for (const ch of delta) {
    const chBytes = utf8Encoder.encode(ch).length;
    if (used + chBytes > remaining) break;
    prefix += ch;
    used += chBytes;
  }
  return { text: current + prefix, truncated: true };
}

export function isCompactionEvent(ev: SystemEvent, sessionId: string): boolean {
  return (
    (ev.type === 'session_summary_progress' ||
      ev.type === 'utility_queued' ||
      ev.type === 'utility_retry' ||
      ev.type === 'compaction_completed' ||
      ev.type === 'session_status_changed' ||
      ev.type === 'error_occurred') &&
    ev.session_id === sessionId
  );
}

/**
 * Merge a freshly fetched snapshot into the currently displayed state without
 * regressing terminal states or newer WS deltas from the same attempt.
 */
export function mergeLiveSnapshot(
  prev: CompactionLiveSnapshot | null,
  incoming: CompactionLiveSnapshot | null,
): CompactionLiveSnapshot | null {
  if (!incoming) return prev;
  if (!prev) return incoming;
  if (incoming.started_at_ms > prev.started_at_ms) return incoming;
  if (incoming.started_at_ms < prev.started_at_ms) return prev;
  if (!prev.active && incoming.active) return prev;
  if (!incoming.active) return incoming;
  if (incoming.attempt > prev.attempt) return incoming;
  if (incoming.attempt < prev.attempt) return prev;

  const keepPrevThinking = prev.thinking_chars > incoming.thinking_chars;
  const keepPrevOutput = prev.output_chars > incoming.output_chars;
  const thinkingText = keepPrevThinking ? prev.thinking_text : incoming.thinking_text;
  const thinkingChars = keepPrevThinking ? prev.thinking_chars : incoming.thinking_chars;
  const thinkingTruncated = keepPrevThinking ? prev.thinking_truncated : incoming.thinking_truncated;
  const outputText = keepPrevOutput ? prev.output_text : incoming.output_text;
  const outputChars = keepPrevOutput ? prev.output_chars : incoming.output_chars;
  const outputTruncated = keepPrevOutput ? prev.output_truncated : incoming.output_truncated;
  const words = keepPrevOutput ? prev.words : incoming.words;

  const stage: CompactionLiveStage = incoming.queued
    ? 'waiting'
    : outputChars > 0
      ? 'writing'
      : thinkingChars > 0
        ? 'thinking'
        : 'reading';

  return {
    ...incoming,
    thinking_text: thinkingText,
    thinking_chars: thinkingChars,
    thinking_truncated: thinkingTruncated,
    output_text: outputText,
    output_chars: outputChars,
    output_truncated: outputTruncated,
    words,
    stage,
  };
}

export function applyCompactionEvent(
  current: CompactionLiveSnapshot | null,
  ev: SystemEvent,
  sessionId: string,
): CompactionLiveSnapshot | null {
  if (!current || !isCompactionEvent(ev, sessionId)) return current;
  if (ev.type === 'session_summary_progress') {
    if (!current.active) return current;
    if (ev.thinking) {
      const next = appendCappedUtf8(
        current.thinking_text,
        ev.delta,
        current.thinking_truncated,
        MAX_THINKING_BYTES,
      );
      return {
        ...current,
        queued: false,
        retry: null,
        thinking_text: next.text,
        thinking_chars: current.thinking_chars + [...ev.delta].length,
        thinking_truncated: next.truncated,
        words: ev.words ?? current.words,
        stage: current.stage === 'writing' ? 'writing' : 'thinking',
      };
    }
    const next = appendCappedUtf8(
      current.output_text,
      ev.delta,
      current.output_truncated,
      MAX_OUTPUT_BYTES,
    );
    return {
      ...current,
      queued: false,
      retry: null,
      output_text: next.text,
      output_chars: current.output_chars + [...ev.delta].length,
      output_truncated: next.truncated,
      words: ev.words ?? (next.truncated ? current.words + countWords(ev.delta) : countWords(next.text)),
      stage: 'writing',
    };
  }
  if (ev.type === 'utility_queued' && current.active) {
    const restored: CompactionLiveStage =
      current.output_chars > 0 ? 'writing' : current.thinking_chars > 0 ? 'thinking' : 'reading';
    return { ...current, queued: ev.waiting, stage: ev.waiting ? 'waiting' : restored };
  }
  if (ev.type === 'utility_retry' && current.active) {
    const base: CompactionLiveSnapshot = ev.discard_preview
      ? {
          ...current,
          thinking_text: '',
          thinking_chars: 0,
          thinking_truncated: false,
          output_text: '',
          output_chars: 0,
          output_truncated: false,
          words: 0,
          stage: 'reading',
        }
      : current;
    return {
      ...base,
      queued: false,
      retry: {
        attempt: ev.attempt,
        max_retries: ev.max_retries,
        retry_in_seconds: ev.retry_in_seconds,
        error: ev.error,
      },
    };
  }
  if (ev.type === 'compaction_completed') {
    const finalSummary = ev.summary ?? current.output_text;
    const capped = appendCappedUtf8('', finalSummary, false, MAX_OUTPUT_BYTES);
    return {
      ...current,
      active: false,
      status: 'completed',
      queued: false,
      retry: null,
      tokens_after: ev.tokens_after,
      compacted_message_count: ev.compacted_message_count,
      output_text: capped.text,
      output_chars: [...finalSummary].length,
      output_truncated: capped.truncated,
      words: countWords(finalSummary),
    };
  }
  if (ev.type === 'error_occurred' && current.active) {
    return {
      ...current,
      active: false,
      status: 'failed',
      queued: false,
      retry: null,
      error: ev.message,
    };
  }
  if (ev.type === 'session_status_changed' && ev.status !== 'running' && current.active) {
    return { ...current, active: false, status: 'stopped', queued: false, retry: null };
  }
  return current;
}
