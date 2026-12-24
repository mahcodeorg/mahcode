import { clsx } from 'clsx';
import { Shuffle } from 'lucide-react';
import { characterOfIcon } from '../avatar3d/catalog';
import { Character3dChoices } from '../avatar3d/Character3dChoices';
import { BotAvatar } from './BotAvatar';
import {
  BOT_ANIMATED_AVATARS,
  BOT_AVATAR_FIRST_ID,
  resolveBotAvatar,
} from './botVisuals';

export interface BotAvatarPickerProps {
  value: string;
  onChange: (icon: string) => void;
  className?: string;
  gridClassName?: string;
  /** Also offer the 3D characters (personal bots only). */
  threeD?: boolean;
}

/**
 * Grid picker for the animated robot avatars (`avatar:200..`).
 * Retired ids resolve to their matching robot for display without mutating `value`.
 */
export function BotAvatarPicker({ value, onChange, className, gridClassName, threeD = false }: BotAvatarPickerProps) {
  const selected = resolveBotAvatar(value);

  const pickRandom = () => {
    const count = BOT_ANIMATED_AVATARS.length;
    if (count === 0) return;
    let pickOffset = Math.floor(Math.random() * count);
    if (pickOffset === selected.index && count > 1) {
      pickOffset = (pickOffset + 1) % count;
    }
    onChange(`avatar:${BOT_AVATAR_FIRST_ID + pickOffset}`);
  };

  return (
    <div className={clsx('space-y-1.5', className)}>
      {threeD ? <Character3dChoices value={value} onChange={onChange} /> : null}
      <div className="flex flex-wrap items-center justify-between gap-2">
        <span className="text-[11px] font-medium text-muted">
          {characterOfIcon(value) ? 'None selected' : selected.label}
        </span>
        <button
          type="button"
          onClick={pickRandom}
          className="inline-flex items-center gap-1 rounded-md border border-border px-2 py-0.5 text-[11px] font-medium text-muted transition-colors hover:bg-fg/5 hover:text-fg focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[rgb(var(--accent))]"
        >
          <Shuffle className="h-3 w-3" aria-hidden />
          Random
        </button>
      </div>

      <div
        role="radiogroup"
        aria-label="Bot avatar"
        className={clsx(
          'scroll-thin grid gap-2 overflow-y-auto rounded-lg border border-border/60 bg-surface/60 p-2',
          gridClassName ?? 'max-h-72 grid-cols-[repeat(auto-fill,minmax(72px,1fr))]',
        )}
      >
        {BOT_ANIMATED_AVATARS.map((robot, idx) => {
          const icon = `avatar:${BOT_AVATAR_FIRST_ID + idx}`;
          const isSelected = selected.id === icon;
          return (
            <button
              key={robot.slug}
              type="button"
              role="radio"
              aria-checked={isSelected}
              aria-label={robot.label}
              title={robot.label}
              onClick={() => onChange(icon)}
              className={clsx(
                'bot-avatar-host flex aspect-square w-full items-center justify-center rounded-xl transition-all focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[rgb(var(--accent))]',
                isSelected
                  ? 'ring-2 ring-[rgb(var(--accent))] ring-offset-1 ring-offset-[rgb(var(--panel))]'
                  : 'opacity-90 hover:opacity-100 hover:brightness-110',
              )}
            >
              <BotAvatar
                icon={icon}
                sizeClass="h-full w-full"
                className="border-0"
                idlePoses={false}
              />
            </button>
          );
        })}
      </div>
    </div>
  );
}
