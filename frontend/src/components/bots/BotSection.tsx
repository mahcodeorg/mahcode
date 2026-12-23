import { clsx } from 'clsx';
import { MAX_BOTS_PER_PROJECT, type BotView } from '../../api/bots';
import type { SessionRecord } from '../../api/types';
import { byCreation } from '../sidebar/botOrder';
import { SectionHeading } from '../sidebar/SectionHeading';
import { BotFace } from './BotFace';
import { BotRow } from './BotRow';
import { writeBotDragData } from './botDrag';
import { botPresence } from './botRowModel';
import { botStatusDot, botStatusLabel } from './botVisuals';

export interface BotSectionProps {
  bots: readonly BotView[];
  /** Each bot's own session record, keyed by session id. */
  sessionsById?: ReadonlyMap<string, SessionRecord>;
  activeSessionId?: string | null;
  compactingSessionIds?: ReadonlySet<string>;
  projectLabel: string;
  /** Map from bot `session_id` to count of running managed worker sessions. */
  runningManagedByBot?: ReadonlyMap<string, number>;
  showModels?: boolean;
  collapsed?: boolean;
  onToggleCollapsed?: () => void;
  onSelectBot?: (bot: BotView) => void;
  onCreateBot?: () => void;
  readOnly?: boolean;
  nowMs?: number;
}

/** A project's BOTS section: one detailed row per bot, or a strip of faces when collapsed. */
export function BotSection({
  bots,
  sessionsById,
  activeSessionId = null,
  compactingSessionIds,
  projectLabel,
  runningManagedByBot,
  showModels = true,
  collapsed = false,
  onToggleCollapsed,
  onSelectBot,
  onCreateBot,
  readOnly = false,
  nowMs,
}: BotSectionProps) {
  // Creation order: the Bots view's arrangement does not apply here.
  const visible = [...bots].sort(byCreation).slice(0, MAX_BOTS_PER_PROJECT);
  const atLimit = bots.length >= MAX_BOTS_PER_PROJECT;
  const canAdd = !readOnly && onCreateBot != null;
  if (visible.length === 0 && !canAdd) return null;

  return (
    <div role="group" aria-label={`${projectLabel} bots`}>
      <SectionHeading
        label="Bots"
        open={!collapsed}
        onToggle={visible.length > 0 ? onToggleCollapsed : undefined}
        add={
          canAdd
            ? {
                label: atLimit
                  ? `Add a bot to ${projectLabel} (max ${MAX_BOTS_PER_PROJECT})`
                  : `Add a bot to ${projectLabel}`,
                disabled: atLimit,
                onAdd: onCreateBot,
              }
            : undefined
        }
      />
      {visible.length === 0 ? null : collapsed ? (
        <div className="flex flex-wrap items-center gap-2.5 px-2 py-1" data-testid="bot-faces">
          {visible.map((bot) => (
            <CompactBot
              key={bot.id}
              bot={bot}
              selected={bot.session_id === activeSessionId}
              runningManagedCount={runningManagedByBot?.get(bot.session_id) ?? 0}
              compactingSessionIds={compactingSessionIds}
              onSelect={onSelectBot}
            />
          ))}
        </div>
      ) : (
        <div className="flex flex-col gap-px">
          {visible.map((bot) => (
            <BotRow
              key={bot.id}
              bot={bot}
              session={sessionsById?.get(bot.session_id)}
              selected={bot.session_id === activeSessionId}
              showModel={showModels}
              runningManagedCount={runningManagedByBot?.get(bot.session_id) ?? 0}
              compactingSessionIds={compactingSessionIds}
              onSelect={onSelectBot}
              nowMs={nowMs}
            />
          ))}
        </div>
      )}
    </div>
  );
}

function CompactBot({
  bot,
  selected,
  runningManagedCount,
  compactingSessionIds,
  onSelect,
}: {
  bot: BotView;
  selected: boolean;
  runningManagedCount: number;
  compactingSessionIds?: ReadonlySet<string>;
  onSelect?: (bot: BotView) => void;
}) {
  const presence = botPresence(bot, runningManagedCount, compactingSessionIds);
  const statusText = botStatusLabel(bot, runningManagedCount, presence.compacting);
  const dot = botStatusDot(bot, runningManagedCount, presence.compacting);
  return (
    <button
      type="button"
      draggable
      title={`${bot.name} (${statusText})`}
      aria-label={`Open bot ${bot.name}, ${statusText}`}
      aria-pressed={selected}
      data-bot-id={bot.id}
      data-bot-session-id={bot.session_id}
      data-bot-activity={presence.activity}
      data-bot-state={presence.activity}
      data-bot-notice={presence.notice ?? undefined}
      onDragStart={(e) => writeBotDragData(e.dataTransfer, bot)}
      onClick={() => onSelect?.(bot)}
      className={clsx(
        'bot-avatar-host relative flex rounded-lg outline-none focus-visible:ring-2 focus-visible:ring-accent',
        selected ? 'ring-2 ring-accent ring-offset-2 ring-offset-[rgb(var(--panel))]' : 'hover:brightness-110',
      )}
    >
      <BotFace
        bot={bot}
        presence={presence}
        runningManagedCount={runningManagedCount}
        sizeClass="h-7 w-7"
        roundedClass="rounded-lg"
      />
      {dot && !dot.compacting ? (
        <span
          role="img"
          aria-label={dot.label}
          data-bot-status-dot={dot.label}
          className={clsx(
            'absolute -right-1 -top-1 z-10 h-2.5 w-2.5 rounded-full border-2 border-[rgb(var(--panel))]',
            dot.className,
          )}
        />
      ) : null}
    </button>
  );
}
