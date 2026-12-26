import { clsx } from 'clsx';
import { ChevronRight, Minimize2, MoreHorizontal } from 'lucide-react';
import type { BotView } from '../../api/bots';
import type { SessionRecord } from '../../api/types';
import { findModelInfo } from '../../lib/models';
import { resolveContextWindow } from '../../session/contextTokens';
import { GaugeBar, SessionCardGauge } from '../sidebar/SessionCardGauge';
import { contextGauge, shortModelName } from '../sidebar/sessionCardStats';
import { modelFamily } from '../sidebar/sessionCardStyle';
import { formatAgo } from '../sidebar/SessionMiniRow';
import { useSessionModels } from '../sidebar/SessionModelsContext';
import { BotFace } from './BotFace';
import { writeBotDragData } from './botDrag';
import { botCountsText, botPresence, botRole, botRowStatus } from './botRowModel';
import { botStatusLabel } from './botVisuals';
import './BotRow.css';

export interface BotRowProps {
  bot: BotView;
  /** The bot's own session, for its last interaction and context window. */
  session?: SessionRecord;
  /** Optional muted project label shown beside the bot's name in flat cross-project views. */
  projectLabel?: string;
  selected?: boolean;
  showModel?: boolean;
  runningManagedCount?: number;
  compactingSessionIds?: ReadonlySet<string>;
  onSelect?: (bot: BotView) => void;
  nowMs?: number;
  /** Expand control for the bot's session list, shown at the end of the last line. */
  sessionsToggle?: {
    count: number;
    expanded: boolean;
    controlsId: string;
    onToggle: () => void;
  };
  /** Leave the session count out of the counts text (the sessions are listed). */
  hideSessionCount?: boolean;
  /** Opens the row's action menu (its "⋯" button or a right-click). */
  onMenu?: (at: { x: number; y: number }) => void;
}

/** One bot in the sidebar: live avatar, name and status, role, context and activity. */
export function BotRow({
  bot,
  session,
  projectLabel,
  selected = false,
  showModel = true,
  runningManagedCount = 0,
  compactingSessionIds,
  onSelect,
  nowMs,
  sessionsToggle,
  hideSessionCount = false,
  onMenu,
}: BotRowProps) {
  const models = useSessionModels();
  const presence = botPresence(bot, runningManagedCount, compactingSessionIds);
  const { compacting, activity, notice } = presence;
  const statusText = botStatusLabel(bot, runningManagedCount, compacting);
  const status = botRowStatus(bot, runningManagedCount, compacting, nowMs);
  const role = botRole(bot);
  const counts = botCountsText(
    hideSessionCount ? { ...bot, managed_session_count: 0 } : bot,
  );
  const modelId = bot.selected_model ?? session?.selected_model;
  const model = showModel ? shortModelName(modelId) : null;
  const gauge = contextGauge(
    bot.context_tokens,
    resolveContextWindow(session?.context_window, findModelInfo(models, modelId)?.contextWindowTokens),
  );
  const lastAt = session ? (session.last_message_at ?? session.updated_at) : null;
  const ago = formatAgo(lastAt, nowMs);
  const showNoticeBadge = notice === 'unread' || notice === 'attention';
  const showCompactedBadge =
    !showNoticeBadge &&
    Boolean(bot.compacted_since_read) &&
    !compacting &&
    bot.status !== 'running' &&
    !bot.quota_blocked &&
    bot.status !== 'faulted' &&
    runningManagedCount === 0;
  const hasTrailingBadge = showNoticeBadge || showCompactedBadge;
  const noticeBadgeTitle =
    notice === 'attention'
      ? bot.attention === 'permission'
        ? 'Needs permission'
        : bot.access_waiting
          ? 'Wants a folder'
          : 'Needs answer'
      : 'New reply';

  const row = (
    <button
      type="button"
      draggable
      title={`${bot.name} (${statusText})`}
      aria-label={`Open bot ${bot.name}, ${statusText}`}
      aria-pressed={selected}
      data-bot-id={bot.id}
      data-bot-session-id={bot.session_id}
      data-bot-activity={activity}
      data-bot-state={activity}
      data-bot-notice={notice ?? undefined}
      onDragStart={(e) => writeBotDragData(e.dataTransfer, bot)}
      onClick={() => onSelect?.(bot)}
      onContextMenu={
        onMenu
          ? (e) => {
              e.preventDefault();
              // The keyboard's menu key gives no pointer position.
              const rect = e.currentTarget.getBoundingClientRect();
              onMenu(e.clientX || e.clientY ? { x: e.clientX, y: e.clientY } : { x: rect.left, y: rect.bottom });
            }
          : undefined
      }
      className={clsx(
        'bot-row bot-avatar-host relative flex w-full items-center gap-2.5 rounded-lg px-2 py-1.5 text-left text-fg outline-none transition-colors focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-accent/60',
        selected ? 'session-card-selected' : 'hover:bg-fg/[0.06]',
      )}
    >
      <BotFace
        bot={bot}
        presence={presence}
        runningManagedCount={runningManagedCount}
        sizeClass="h-[52px] w-[52px]"
      />
      <span className="flex min-w-0 flex-1 flex-col justify-center">
        <span className="flex h-[18px] min-w-0 items-center gap-2">
          <span className="flex min-w-0 flex-1 items-center gap-1.5">
            <span className="min-w-0 truncate text-[13px] font-semibold">{bot.name}</span>
            {projectLabel ? (
              <span
                className="max-w-[96px] shrink-0 truncate rounded bg-fg/[0.06] px-1.5 py-px text-[10px] font-medium text-muted/80"
                data-testid="bot-row-project"
                title={projectLabel}
              >
                {projectLabel}
              </span>
            ) : null}
          </span>
          {status ? (
            <span className={clsx('shrink-0 text-[11px]', status.className)} data-testid="bot-row-status">
              {status.label}
            </span>
          ) : null}
          {/* Room for the menu button, which cannot sit inside this button. */}
          {onMenu && !hasTrailingBadge ? (
            // With a mouse the button only shows on hover, so the name keeps the room until then.
            <span className="w-4 shrink-0 can-hover:hidden can-hover:group-focus-within/bot:block can-hover:group-hover/bot:block" aria-hidden />
          ) : null}
        </span>
        {role ? (
          <span className="truncate text-[12px] leading-4 text-muted" data-testid="bot-row-role" title={role.title}>
            {role.text}
          </span>
        ) : null}
        <span
          data-testid="bot-row-meta"
          className="mt-0.5 flex h-4 min-w-0 items-center gap-x-1.5 whitespace-nowrap text-[11px] leading-4 text-muted"
        >
          <GaugeBar gauge={gauge} live={bot.status === 'running'} className="bot-row-bar h-1 w-9" />
          <SessionCardGauge gauge={gauge} />
          {model ? (
            <span
              className="model-chip min-w-0 truncate rounded-full px-1.5 text-[10px] font-medium"
              data-testid="bot-row-model"
              data-family={modelFamily(modelId)}
              title={model}
            >
              {model}
            </span>
          ) : null}
          {/* Zero basis: the counts only take what is left, so they truncate first. */}
          <span className="bot-row-counts min-w-0 flex-1 truncate text-faint" data-testid="bot-row-counts" title={counts || undefined}>
            {counts}
          </span>
          {ago && lastAt ? (
            <span
              className={clsx('shrink-0 text-faint', sessionsToggle && 'bot-row-ago-yields')}
              data-testid="bot-row-ago"
              title={`Last interaction: ${new Date(lastAt).toLocaleString()}`}
            >
              {ago}
            </span>
          ) : null}
          {/* Room for the expand control, which cannot sit inside this button. */}
          {sessionsToggle && !hasTrailingBadge ? <span className="w-8 shrink-0" aria-hidden /> : null}
        </span>
      </span>
      {hasTrailingBadge ? (
        <span
          data-testid="bot-row-trailing-badge"
          className="flex shrink-0 items-center gap-1.5"
        >
          {showNoticeBadge ? (
            <span
              aria-hidden
              data-testid="bot-row-notice-badge"
              data-notice-kind={notice === 'attention' ? 'question' : 'update'}
              title={noticeBadgeTitle}
              className={clsx(
                'flex h-7 w-7 shrink-0 select-none items-center justify-center rounded-full border text-base font-extrabold leading-none',
                notice === 'attention'
                  ? 'border-warn/45 bg-warn/15 text-working-ink bot-attention-ring'
                  : 'border-success/45 bg-success/15 text-success',
              )}
            >
              {notice === 'attention' ? '?' : '!'}
            </span>
          ) : (
            <span
              aria-hidden
              data-testid="bot-row-compacted-badge"
              title="Context compacted while you were away"
              className="flex h-5 w-5 shrink-0 items-center justify-center rounded-full border border-accent/30 bg-accent/10 text-accent/85"
            >
              <Minimize2 size={12} aria-hidden />
            </span>
          )}
          {sessionsToggle ? (
            <span className="w-8 shrink-0" aria-hidden />
          ) : onMenu ? (
            <span
              className="w-5 shrink-0 can-hover:hidden can-hover:group-focus-within/bot:block can-hover:group-hover/bot:block"
              aria-hidden
            />
          ) : null}
        </span>
      ) : null}
    </button>
  );

  return (
    <div className="group/bot relative">
      {row}
      {onMenu ? (
        <button
          type="button"
          data-bot-menu={bot.id}
          aria-haspopup="menu"
          aria-label={`${bot.name} actions`}
          title="Bot actions"
          onClick={(e) => {
            const rect = e.currentTarget.getBoundingClientRect();
            onMenu({ x: rect.left, y: rect.bottom + 2 });
          }}
          className={clsx(
            'absolute right-1.5 flex h-5 w-5 items-center justify-center rounded-md text-muted outline-none transition hover:bg-fg/[0.12] hover:text-fg focus-visible:ring-2 focus-visible:ring-accent/60',
            'can-hover:opacity-0 can-hover:focus-visible:opacity-100 can-hover:group-hover/bot:opacity-100',
            'touch:after:absolute touch:after:-inset-2',
            // Level with the name, which sits lower without a role line.
            role ? 'top-1.5' : 'top-3.5',
          )}
        >
          <MoreHorizontal size={13} aria-hidden />
        </button>
      ) : null}
      {sessionsToggle ? (
        <button
          type="button"
          data-testid="bot-sessions-toggle"
          aria-expanded={sessionsToggle.expanded}
          aria-controls={sessionsToggle.controlsId}
          aria-label={`${bot.name} sessions (${sessionsToggle.count})`}
          title={sessionsToggle.expanded ? 'Hide idle sessions' : 'Show all sessions'}
          onClick={sessionsToggle.onToggle}
          className={clsx(
            'absolute right-2 flex h-5 w-8 items-center justify-center gap-px rounded-md bg-fg/[0.06] text-[11px] leading-none tabular-nums text-muted outline-none transition-colors hover:bg-fg/[0.12] hover:text-fg focus-visible:ring-2 focus-visible:ring-accent/60',
            // A larger hit area for fingers than the visible chip.
            'touch:after:absolute touch:after:-inset-x-1.5 touch:after:-bottom-1 touch:after:-top-5',
            // The last line sits higher on a row without a role line.
            role ? 'bottom-1' : 'bottom-3',
          )}
        >
          <ChevronRight
            size={11}
            aria-hidden
            className={clsx(
              'transition-transform motion-reduce:transition-none',
              sessionsToggle.expanded && 'rotate-90',
            )}
          />
          {sessionsToggle.count}
        </button>
      ) : null}
    </div>
  );
}
