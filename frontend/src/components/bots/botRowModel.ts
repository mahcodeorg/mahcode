// Pure helpers behind the sidebar's bot rows.

import type { BotView } from '../../api/bots';
import { formatQuotaBotStatus } from '../../lib/quotaLimitCard';
import { firstInstructionLine, summarizeInstructions } from './instructionSummary';
import { botActivityBorderClass, botActivityState, botAvatarNotice, compactingLabel } from './botVisuals';

export interface BotRowStatus {
  label: string;
  /** Text colour class of the label. */
  className: string;
}

/**
 * The short status on a bot row, or null when idle. Same precedence as
 * `botAvatarMood`, with a failed session right after attention.
 */
export function botRowStatus(
  bot: Pick<BotView, 'status' | 'unread' | 'compacted_since_read' | 'attention' | 'compacting' | 'summarizing' | 'access_waiting' | 'quota_blocked'>,
  runningManagedCount = 0,
  compacting = false,
  nowMs?: number,
): BotRowStatus | null {
  if (compacting || bot.compacting) return { label: compactingLabel(bot), className: 'text-accent' };
  if (bot.attention) {
    return {
      label: bot.attention === 'permission' ? 'Needs permission' : 'Needs answer',
      className: 'text-working-ink',
    };
  }
  if (bot.access_waiting) return { label: 'Wants a folder', className: 'text-working-ink' };
  if (bot.status === 'running') return { label: 'Working', className: 'text-accent' };
  if (bot.quota_blocked) return { label: formatQuotaBotStatus(bot.quota_blocked, nowMs), className: 'text-warn' };
  if (bot.status === 'faulted') return { label: 'Failed', className: 'text-danger' };
  if (runningManagedCount > 0) return { label: 'Waiting', className: 'text-accent' };
  if (bot.unread) return { label: 'New reply', className: 'text-success' };
  if (bot.compacted_since_read) return { label: 'Compacted', className: 'text-accent/80' };
  return null;
}

export interface BotRole {
  text: string;
  title: string;
}

/** The role line: the bot's description, otherwise the first line of its instructions. */
export function botRole(bot: Pick<BotView, 'description' | 'instructions'>): BotRole | null {
  const description = bot.description?.trim();
  if (description) return { text: description, title: description };
  const text = firstInstructionLine(bot.instructions);
  return text ? { text, title: summarizeInstructions(bot.instructions) ?? text } : null;
}

function plural(count: number, noun: string): string {
  return `${count} ${noun}${count === 1 ? '' : 's'}`;
}

/** `2 sessions · 1 schedule`; zero counts are omitted. */
export function botCountsText(bot: Pick<BotView, 'managed_session_count' | 'schedule_count'>): string {
  return [
    bot.managed_session_count > 0 ? plural(bot.managed_session_count, 'session') : null,
    bot.schedule_count > 0 ? plural(bot.schedule_count, 'schedule') : null,
  ]
    .filter(Boolean)
    .join(' · ');
}

/** Activity, notice and compaction flags shared by the bot row and the collapsed face. */
export function botPresence(
  bot: BotView,
  runningManagedCount: number,
  compactingSessionIds?: ReadonlySet<string>,
) {
  const compacting =
    Boolean(bot.compacting || bot.summarizing) || (compactingSessionIds?.has(bot.session_id) ?? false);
  const activity = botActivityState(bot, runningManagedCount, compacting);
  const notice = botAvatarNotice(bot, compacting);
  const borderClass = notice ? null : botActivityBorderClass(activity);
  return { compacting, activity, notice, borderClass };
}

/** Key in the synced `collapsed` set marking a project's BOTS section as collapsed. */
export function botsCollapsedKey(projectId: string): string {
  return `bots:${projectId}`;
}
