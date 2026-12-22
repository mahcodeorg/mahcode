import { clsx } from 'clsx';
import { Bot, Plus, SquarePen } from 'lucide-react';
import { useRef, useState } from 'react';
import { MAX_BOTS_PER_PROJECT, type BotView } from '../../api/bots';
import { Menu, MenuItem } from '../ui/Menu';
import { BotAvatar } from './BotAvatar';
import { botColorStyle, botStatusDot, botStatusLabel } from './botVisuals';

export interface ProjectBotStripProps {
  bots: readonly BotView[];
  activeSessionId?: string | null;
  projectLabel?: string;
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

/**
 * Compact row of up to 4 square bot avatars rendered directly beneath a
 * project header and above its workspaces.
 */
export function ProjectBotStrip({
  bots,
  activeSessionId = null,
  projectLabel,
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
        const dot = botStatusDot(bot);
        const active = activeSessionId != null && bot.session_id === activeSessionId;
        const statusText = botStatusLabel(bot);
        return (
          <button
            key={bot.id}
            type="button"
            title={`${bot.name} (${statusText})`}
            aria-label={`Open bot ${bot.name}, ${statusText}`}
            aria-pressed={active}
            data-bot-id={bot.id}
            data-bot-session-id={bot.session_id}
            onClick={() => onSelectBot?.(bot)}
            className={clsx(
              'relative flex h-12 w-12 shrink-0 items-center justify-center rounded-xl transition-all focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent',
              active ? clsx('ring-2 ring-offset-1 ring-offset-[rgb(var(--panel))]', style.ring) : 'hover:brightness-110',
            )}
          >
            <BotAvatar icon={bot.icon} sizeClass="h-12 w-12" />
            {dot ? (
              <span
                role="img"
                aria-label={dot.label}
                data-bot-status-dot={dot.label}
                className={clsx(
                  'absolute -right-0.5 -top-0.5 h-3 w-3 rounded-full border-2 border-[rgb(var(--panel))]',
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
