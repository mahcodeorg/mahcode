// Wording shared by the Bot Context views.

import type {
  BotContextAction,
  BotContextSection,
  BotContextStage,
  BotContextTrigger,
} from '../../../../api/botContext';
import type { ModelRetry } from '../../../../api/types';
import { relativeTime, retryText, WAITING_FOR_SLOT } from '../../../../lib/format';

export const SECTION_LABELS: Record<BotContextSection, string> = {
  focus: 'Focus',
  active_work: 'Active work',
  decisions: 'Decisions',
  preferences: 'Preferences',
  open_questions: 'Open questions',
  key_facts: 'Key facts',
};

export const STAGE_LABELS: Record<BotContextStage, string> = {
  reading: 'Reading new messages',
  extracting: 'Extracting facts',
  verifying: 'Verifying',
  saving: 'Saving',
  cleaning: 'Cleaning up',
};

export const ACTION_LABELS: Record<BotContextAction, string> = {
  add: 'Added',
  update: 'Updated',
  confirm: 'Confirmed',
  done: 'Marked done',
  outdated: 'Marked outdated',
  archive: 'Archived',
  delete: 'Deleted',
  undo: 'Undone',
};

export const TRIGGER_LABELS: Record<BotContextTrigger, string> = {
  compaction: 'compaction',
  idle: 'background update',
  limit: 'update before compaction',
  manual: 'manual update',
  user: 'hand edit',
};

export const CONTEXT_SETTING_TITLE = 'Keep Bot Context';
export const CONTEXT_SETTING_HELP =
  'Keeps a short page of lasting facts for this bot. It is updated in the background once the chat has been quiet for 40 minutes, or shortly before a busy chat is compacted for its size.';

/** "Extracting facts · part 2 of 5". */
export function progressText(
  progress: { stage: BotContextStage | null; chunk: number; chunks: number; retry?: ModelRetry; queued?: boolean } | null,
  fallback = 'Starting…',
): string {
  if (!progress?.stage) return fallback;
  const part = progress.chunks > 1 ? ` · part ${progress.chunk} of ${progress.chunks}` : '';
  const note = progress.queued ? WAITING_FOR_SLOT : progress.retry ? retryText(progress.retry) : '';
  return `${STAGE_LABELS[progress.stage]}${part}${note ? ` · ${note}` : ''}`;
}

export function timeAgo(ms: number | null, now?: number): string {
  return ms === null ? 'never' : relativeTime(new Date(ms).toISOString(), now);
}

export function plural(n: number, word: string): string {
  return `${n} ${word}${n === 1 ? '' : 's'}`;
}

/** "Read 40 of 120 messages (33%)", during the first reading. */
export function historyText(read: number | null, total: number | null): string | null {
  if (read === null || total === null || total === 0) return null;
  return `Read ${read} of ${plural(total, 'message')} (${Math.floor((read / total) * 100)}%)`;
}
