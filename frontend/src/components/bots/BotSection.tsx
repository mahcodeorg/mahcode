import { clsx } from 'clsx';
import { useMemo } from 'react';
import type { BotView } from '../../api/bots';
import type { SessionRecord } from '../../api/types';
import { sortByOrder, stepMove, type OrderMove } from '../../sidebar/order';
import { byCreation } from '../sidebar/botOrder';
import { ReorderDropLine } from '../sidebar/DropLine';
import { SectionHeading } from '../sidebar/SectionHeading';
import { useDragReorder } from '../sidebar/useDragReorder';
import { BotFace } from './BotFace';
import { BotRow } from './BotRow';
import { writeBotDragData } from './botDrag';
import { botPresence } from './botRowModel';
import { botStatusDot, botStatusLabel } from './botVisuals';
import { useBotMenu } from './useBotMenu';

const NO_ORDER: readonly string[] = [];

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
  botOrder?: readonly string[];
  /** Every bot id across projects in creation order, so other projects' bots keep their place. */
  knownBotIds?: readonly string[];
  onMoveBot?: (move: OrderMove, known: string[]) => void;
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
  botOrder = NO_ORDER,
  knownBotIds,
  onMoveBot,
  onToggleCollapsed,
  onSelectBot,
  onCreateBot,
  readOnly = false,
  nowMs,
}: BotSectionProps) {
  const byCreated = useMemo(() => [...bots].sort(byCreation), [bots]);
  const visible = useMemo(
    () => sortByOrder(byCreated, botOrder, (bot) => bot.id),
    [byCreated, botOrder],
  );
  const visibleIds = visible.map((bot) => bot.id);
  const canReorder = !readOnly && onMoveBot != null;
  const move = (change: OrderMove) => {
    onMoveBot?.(
      change,
      knownBotIds ? [...knownBotIds] : byCreated.map((bot) => bot.id),
    );
  };
  const drag = useDragReorder({ ids: visibleIds, onMove: move });
  const step = (id: string, delta: -1 | 1) => {
    const change = stepMove(visibleIds, id, delta);
    if (!change) return undefined;
    return () => {
      move(change);
      requestAnimationFrame(() =>
        document.querySelector<HTMLElement>(`[data-bot-menu="${CSS.escape(id)}"]`)?.focus(),
      );
    };
  };
  const canAdd = !readOnly && onCreateBot != null;
  const { onMenu, menu } = useBotMenu(
    canReorder ? (id) => ({ onUp: step(id, -1), onDown: step(id, 1) }) : undefined,
  );
  if (visible.length === 0 && !canAdd) return null;

  return (
    <div role="group" aria-label={`${projectLabel} bots`}>
      <SectionHeading
        label="Bots"
        open={!collapsed}
        onToggle={visible.length > 0 ? onToggleCollapsed : undefined}
        add={
          canAdd
            ? { label: `Add a bot to ${projectLabel}`, onAdd: onCreateBot }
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
              onMenu={onMenu(bot)}
            />
          ))}
        </div>
      ) : (
        <div className="flex flex-col gap-px">
          {visible.map((bot) => {
            const dropPlace = canReorder ? drag.dropPlace(bot.id) : null;
            return (
              <div
                key={bot.id}
                data-testid="bot-item"
                className={clsx('relative flex flex-col', canReorder && drag.dragId === bot.id && 'opacity-50')}
                {...(canReorder ? drag.itemProps(bot.id) : {})}
              >
                {dropPlace ? <ReorderDropLine place={dropPlace} /> : null}
                <BotRow
                  bot={bot}
                  session={sessionsById?.get(bot.session_id)}
                  selected={bot.session_id === activeSessionId}
                  showModel={showModels}
                  runningManagedCount={runningManagedByBot?.get(bot.session_id) ?? 0}
                  compactingSessionIds={compactingSessionIds}
                  onSelect={onSelectBot}
                  nowMs={nowMs}
                  onMenu={onMenu(bot)}
                />
              </div>
            );
          })}
        </div>
      )}
      {menu}
    </div>
  );
}

function CompactBot({
  bot,
  selected,
  runningManagedCount,
  compactingSessionIds,
  onSelect,
  onMenu,
}: {
  bot: BotView;
  selected: boolean;
  runningManagedCount: number;
  compactingSessionIds?: ReadonlySet<string>;
  onSelect?: (bot: BotView) => void;
  onMenu?: (at: { x: number; y: number }) => void;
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
      onDragStart={(e) => {
        e.stopPropagation();
        writeBotDragData(e.dataTransfer, bot);
      }}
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
