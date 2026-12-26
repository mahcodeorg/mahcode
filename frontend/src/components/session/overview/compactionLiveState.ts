import type {
  CompactionLiveSnapshot,
  CompactionLiveStage,
  CompactionLiveStatus,
  SystemEvent,
} from '../../../api/types';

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

export function countWords(text: string): number {
  const trimmed = text.trim();
  return trimmed ? trimmed.split(/\s+/).length : 0;
}

export function approxKChars(chars: number): string {
  if (chars < 1000) return `${chars.toLocaleString()} chars`;
  return `~${Math.round(chars / 1000).toLocaleString()}k chars`;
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

export function applyCompactionEvent(
  current: CompactionLiveSnapshot | null,
  ev: SystemEvent,
  sessionId: string,
): CompactionLiveSnapshot | null {
  if (!current || !isCompactionEvent(ev, sessionId)) return current;
  if (ev.type === 'session_summary_progress') {
    if (!current.active) return current;
    const nextThinking = ev.thinking ? current.thinking_text + ev.delta : current.thinking_text;
    const nextOutput = ev.thinking ? current.output_text : current.output_text + ev.delta;
    return {
      ...current,
      queued: false,
      retry: null,
      thinking_text: nextThinking,
      thinking_chars: ev.thinking ? current.thinking_chars + ev.delta.length : current.thinking_chars,
      output_text: nextOutput,
      output_chars: ev.thinking ? current.output_chars : current.output_chars + ev.delta.length,
      words: ev.words ?? countWords(nextOutput),
      stage: ev.thinking ? (current.stage === 'writing' ? 'writing' : 'thinking') : 'writing',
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
    return {
      ...current,
      active: false,
      status: 'completed',
      queued: false,
      retry: null,
      tokens_after: ev.tokens_after,
      compacted_message_count: ev.compacted_message_count,
      output_text: finalSummary,
      output_chars: finalSummary.length,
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
