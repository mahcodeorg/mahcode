import { clsx } from 'clsx';
import { Shuffle } from 'lucide-react';
import { BotAvatar } from './BotAvatar';
import { BOT_AVATAR_COUNT, parseBotAvatarIndex } from './botVisuals';

export interface BotAvatarPickerProps {
  value: string;
  onChange: (icon: string) => void;
  className?: string;
}

const AVATAR_INDICES = Array.from({ length: BOT_AVATAR_COUNT }, (_, idx) => idx);

/**
 * Scrollable grid picker for the 100 robot avatar tiles (`avatar:0`..`avatar:99`).
 */
export function BotAvatarPicker({ value, onChange, className }: BotAvatarPickerProps) {
  const selectedIndex = parseBotAvatarIndex(value);

  const pickRandom = () => {
    let next = Math.floor(Math.random() * BOT_AVATAR_COUNT);
    if (next === selectedIndex && BOT_AVATAR_COUNT > 1) {
      next = (next + 1) % BOT_AVATAR_COUNT;
    }
    onChange(`avatar:${next}`);
  };

  return (
    <div className={clsx('space-y-1.5', className)}>
      <div className="flex items-center justify-between gap-2">
        <span className="text-[11px] font-medium text-muted tabular-nums">
          #{selectedIndex + 1} / {BOT_AVATAR_COUNT}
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
        className="scroll-thin grid max-h-56 grid-cols-5 gap-1.5 overflow-y-auto rounded-lg border border-border/60 bg-surface/60 p-1.5 sm:grid-cols-8"
      >
        {AVATAR_INDICES.map((idx) => {
          const icon = `avatar:${idx}`;
          const selected = selectedIndex === idx;
          return (
            <button
              key={icon}
              type="button"
              role="radio"
              aria-checked={selected}
              aria-label={`Avatar #${idx + 1}`}
              title={`Avatar #${idx + 1}`}
              onClick={() => onChange(icon)}
              className={clsx(
                'flex h-11 w-11 items-center justify-center rounded-xl transition-all focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[rgb(var(--accent))]',
                selected
                  ? 'ring-2 ring-[rgb(var(--accent))] ring-offset-1 ring-offset-[rgb(var(--panel))]'
                  : 'opacity-90 hover:opacity-100 hover:brightness-110',
              )}
            >
              <BotAvatar icon={icon} sizeClass="h-11 w-11" className="border-0" />
            </button>
          );
        })}
      </div>
    </div>
  );
}
