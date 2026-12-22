import { clsx } from 'clsx';
import { Plus } from 'lucide-react';
import { MAX_BOTS_PER_PROJECT, type BotView } from '../../api/bots';
import { BotAvatar } from './BotAvatar';
import {
  botActivityBorderClass,
  botActivityState,
  botAvatarNotice,
  botColorStyle,
  botStatusDot,
  botStatusLabel,
} from './botVisuals';

export interface ProjectBotStripProps {
  bots: readonly BotView[];
  activeSessionId?: string | null;
  compactingSessionIds?: ReadonlySet<string>;
  projectLabel?: string;
  /** Map from bot `session_id` to count of running managed worker sessions. */
  runningManagedByBot?: ReadonlyMap<string, number>;
  onSelectBot?: (bot: BotView) => void;
  onCreateBot?: () => void;
  readOnly?: boolean;
}

/**
 * Compact row of up to 4 square bot avatars rendered directly beneath a
 * project header and above its workspaces.
 */
export function ProjectBotStrip({
  bots,
  activeSessionId = null,
  compactingSessionIds,
  projectLabel,
  runningManagedByBot,
  onSelectBot,
  onCreateBot,
  readOnly = false,
}: ProjectBotStripProps) {
  const visibleBots = bots.slice(0, MAX_BOTS_PER_PROJECT);
  const canAdd = !readOnly && onCreateBot != null && bots.length < MAX_BOTS_PER_PROJECT;

  if (visibleBots.length === 0 && !canAdd) return null;

  return (
    <div
      role="group"
      aria-label={projectLabel ? `${projectLabel} bots` : 'Project bots'}
      className="flex flex-wrap items-center gap-2 px-1 py-1.5"
    >
      {visibleBots.map((bot) => {
        const style = botColorStyle(bot.color);
        const runningManagedCount = runningManagedByBot?.get(bot.session_id) ?? 0;
        const isCompacting = compactingSessionIds?.has(bot.session_id) ?? false;
        const activity = botActivityState(bot, runningManagedCount, isCompacting);
        const notice = botAvatarNotice(bot, isCompacting);
        const borderClass = notice ? null : botActivityBorderClass(activity);
        const dot = botStatusDot(bot, runningManagedCount, isCompacting);
        const active = activeSessionId != null && bot.session_id === activeSessionId;
        const statusText = botStatusLabel(bot, runningManagedCount, isCompacting);
        return (
          <button
            key={bot.id}
            type="button"
            title={`${bot.name} (${statusText})`}
            aria-label={`Open bot ${bot.name}, ${statusText}`}
            aria-pressed={active}
            data-bot-id={bot.id}
            data-bot-session-id={bot.session_id}
            data-bot-activity={activity}
            data-bot-state={activity}
            data-bot-notice={notice ?? undefined}
            onClick={() => onSelectBot?.(bot)}
            className={clsx(
              'relative flex h-12 w-12 shrink-0 items-center justify-center rounded-xl transition-all focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent',
              active && !isCompacting && !notice
                ? clsx('ring-2 ring-offset-1 ring-offset-[rgb(var(--panel))]', style.ring)
                : !isCompacting && 'hover:brightness-110',
            )}
          >
            <span
              className={clsx(
                'flex h-full w-full items-center justify-center rounded-xl',
                borderClass,
              )}
            >
              <BotAvatar
                icon={bot.icon}
                sizeClass="h-full w-full"
                compacting={isCompacting}
                className={clsx(
                  borderClass && 'border-transparent',
                  notice === 'attention' && 'border-warn/80 ring-2 ring-warn/80 bot-attention-ring',
                  notice === 'unread' && 'border-success/80 ring-2 ring-success/80 bot-unread-ring',
                )}
              />
            </span>
            {dot && !dot.compacting ? (
              <span
                role="img"
                aria-label={dot.label}
                data-bot-status-dot={dot.label}
                className={clsx(
                  'absolute -right-0.5 -top-0.5 z-10 h-3 w-3 rounded-full border-2 border-[rgb(var(--panel))]',
                  dot.className,
                )}
              />
            ) : null}
          </button>
        );
      })}

      {canAdd ? (
        <button
          type="button"
          onClick={onCreateBot}
          title={projectLabel ? `Add bot to ${projectLabel}` : 'Add bot'}
          aria-label={projectLabel ? `Add bot to ${projectLabel}` : 'Add bot'}
          className="flex h-12 w-12 shrink-0 items-center justify-center rounded-xl border border-dashed border-border text-faint transition-colors hover:border-faint hover:bg-fg/5 hover:text-fg focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent"
        >
          <Plus size={18} aria-hidden />
        </button>
      ) : null}
    </div>
  );
}
