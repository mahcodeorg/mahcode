import { clsx } from 'clsx';
import { Bot, Plus, SquarePen } from 'lucide-react';
import { useRef, useState } from 'react';
import { MAX_BOTS_PER_PROJECT, type BotView } from '../../api/bots';
import { BOT_DRAG_TYPE, SESSION_DRAG_TYPE } from '../../tabs/pinnedTabs';
import { Menu, MenuItem } from '../ui/Menu';
import { BotAvatar } from './BotAvatar';
import {
  botActivityBorderClass,
  botActivityState,
  botAvatarMood,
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
  onNewSession?: () => void;
  readOnly?: boolean;
}

export interface ProjectAddMenuOption {
  id: 'add-bot' | 'new-session';
  label: string;
  disabled: boolean;
  onSelect: () => void;
}

export interface ProjectAddMenuItemsProps {
  atBotLimit: boolean;
  onCreateBot?: () => void;
  onNewSession?: () => void;
  onClose: () => void;
}

export function buildProjectAddMenuOptions({
  atBotLimit,
  onCreateBot,
  onNewSession,
  onClose,
}: ProjectAddMenuItemsProps): ProjectAddMenuOption[] {
  const options: ProjectAddMenuOption[] = [];
  if (onCreateBot != null) {
    options.push({
      id: 'add-bot',
      label: atBotLimit ? `Add a bot (max ${MAX_BOTS_PER_PROJECT})` : 'Add a bot',
      disabled: atBotLimit,
      onSelect: () => {
        if (atBotLimit) return;
        onClose();
        onCreateBot();
      },
    });
  }
  if (onNewSession != null) {
    options.push({
      id: 'new-session',
      label: 'New session',
      disabled: false,
      onSelect: () => {
        onClose();
        onNewSession();
      },
    });
  }
  return options;
}

export function ProjectAddMenuItems(props: ProjectAddMenuItemsProps) {
  const options = buildProjectAddMenuOptions(props);
  return (
    <>
      {options.map((option) => (
        <MenuItem
          key={option.id}
          icon={
            option.id === 'add-bot' ? (
              <Bot className="h-4 w-4" aria-hidden />
            ) : (
              <SquarePen className="h-4 w-4" aria-hidden />
            )
          }
          disabled={option.disabled}
          onSelect={option.onSelect}
        >
          {option.label}
        </MenuItem>
      ))}
    </>
  );
}

/** Populate `dataTransfer` when dragging a project bot into the tab bar. */
export function writeBotDragData(
  dataTransfer: Pick<DataTransfer, 'setData' | 'effectAllowed'>,
  bot: Pick<BotView, 'id' | 'session_id'>,
): void {
  dataTransfer.setData(SESSION_DRAG_TYPE, bot.session_id);
  dataTransfer.setData(BOT_DRAG_TYPE, bot.id);
  dataTransfer.effectAllowed = 'move';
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
  onNewSession,
  readOnly = false,
}: ProjectBotStripProps) {
  const [menuOpen, setMenuOpen] = useState(false);
  const addRef = useRef<HTMLButtonElement>(null);
  const visibleBots = bots.slice(0, MAX_BOTS_PER_PROJECT);
  const atBotLimit = bots.length >= MAX_BOTS_PER_PROJECT;
  const canAddBot = !readOnly && onCreateBot != null && !atBotLimit;
  const canNewSession = !readOnly && onNewSession != null;
  const showAddButton = canAddBot || canNewSession;
  const addLabel = projectLabel ? `Add bot or session to ${projectLabel}` : 'Add bot or session';

  if (visibleBots.length === 0 && !showAddButton) return null;

  return (
    <div
      role="group"
      aria-label={projectLabel ? `${projectLabel} bots` : 'Project bots'}
      className="flex flex-wrap items-center gap-2 px-1 py-1.5"
    >
      {visibleBots.map((bot) => {
        const style = botColorStyle(bot.color);
        const runningManagedCount = runningManagedByBot?.get(bot.session_id) ?? 0;
        const isCompacting =
          Boolean(bot.compacting) || (compactingSessionIds?.has(bot.session_id) ?? false);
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
            draggable
            title={`${bot.name} (${statusText})`}
            aria-label={`Open bot ${bot.name}, ${statusText}`}
            aria-pressed={active}
            data-bot-id={bot.id}
            data-bot-session-id={bot.session_id}
            data-bot-activity={activity}
            data-bot-state={activity}
            data-bot-notice={notice ?? undefined}
            onDragStart={(e) => writeBotDragData(e.dataTransfer, bot)}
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
                mood={botAvatarMood(bot, runningManagedCount, isCompacting)}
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

      {showAddButton ? (
        <>
          <button
            ref={addRef}
            type="button"
            onClick={() => setMenuOpen((open) => !open)}
            title={addLabel}
            aria-label={addLabel}
            aria-haspopup="menu"
            aria-expanded={menuOpen}
            className="flex h-12 w-12 shrink-0 items-center justify-center rounded-xl border border-dashed border-border text-faint transition-colors hover:border-faint hover:bg-fg/5 hover:text-fg focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent"
          >
            <Plus size={18} aria-hidden />
          </button>
          {menuOpen ? (
            <Menu
              anchorRef={addRef}
              onClose={() => setMenuOpen(false)}
              label={addLabel}
              align="start"
              width={210}
            >
              <ProjectAddMenuItems
                atBotLimit={atBotLimit}
                onCreateBot={onCreateBot}
                onNewSession={onNewSession}
                onClose={() => setMenuOpen(false)}
              />
            </Menu>
          ) : null}
        </>
      ) : null}
    </div>
  );
}
