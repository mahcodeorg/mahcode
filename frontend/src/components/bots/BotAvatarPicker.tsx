import { clsx } from 'clsx';
import { Shuffle } from 'lucide-react';
import { useState } from 'react';
import { BotAvatar } from './BotAvatar';
import { BOT_AVATAR_COUNT, BOT_AVATARS_PER_SHEET, parseBotAvatarIndex } from './botVisuals';

export interface BotAvatarPickerProps {
  value: string;
  onChange: (icon: string) => void;
  className?: string;
  gridClassName?: string;
}

type AvatarPackId = 'all' | 'robots' | 'cyber';

const AVATAR_PACKS: ReadonlyArray<{
  id: AvatarPackId;
  label: string;
  indices: number[];
}> = [
  {
    id: 'all',
    label: 'All',
    indices: Array.from({ length: BOT_AVATAR_COUNT }, (_, idx) => idx),
  },
  {
    id: 'robots',
    label: 'Robots',
    indices: Array.from({ length: BOT_AVATARS_PER_SHEET }, (_, idx) => idx),
  },
  {
    id: 'cyber',
    label: 'Cyber',
    indices: Array.from(
      { length: BOT_AVATARS_PER_SHEET },
      (_, idx) => BOT_AVATARS_PER_SHEET + idx,
    ),
  },
];

/**
 * Scrollable grid picker for the 200 bot avatar tiles (`avatar:0`..`avatar:199`)
 * across the Robots (`0..99`) and Cyber (`100..199`) sprite sheets.
 */
export function BotAvatarPicker({ value, onChange, className, gridClassName }: BotAvatarPickerProps) {
  const [pack, setPack] = useState<AvatarPackId>('all');
  const selectedIndex = parseBotAvatarIndex(value);
  const activePack = AVATAR_PACKS.find((p) => p.id === pack) ?? AVATAR_PACKS[0]!;
  const visibleIndices = activePack.indices;

  const pickRandom = () => {
    const pool = visibleIndices;
    if (pool.length === 0) return;
    let pickOffset = Math.floor(Math.random() * pool.length);
    if (pool[pickOffset] === selectedIndex && pool.length > 1) {
      pickOffset = (pickOffset + 1) % pool.length;
    }
    const next = pool[pickOffset];
    if (next !== undefined) {
      onChange(`avatar:${next}`);
    }
  };

  return (
    <div className={clsx('space-y-1.5', className)}>
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="flex items-center gap-2">
          <span className="text-[11px] font-medium text-muted tabular-nums">
            #{selectedIndex + 1} / {BOT_AVATAR_COUNT}
          </span>
          <div
            role="tablist"
            aria-label="Avatar pack"
            className="inline-flex items-center rounded-md border border-border bg-surface/60 p-0.5"
          >
            {AVATAR_PACKS.map((option) => {
              const active = option.id === activePack.id;
              return (
                <button
                  key={option.id}
                  type="button"
                  role="tab"
                  aria-selected={active}
                  onClick={() => setPack(option.id)}
                  className={clsx(
                    'rounded px-1.5 py-0.5 text-[10px] font-medium transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[rgb(var(--accent))]',
                    active
                      ? 'bg-fg/10 text-fg'
                      : 'text-muted hover:text-fg',
                  )}
                >
                  {option.label}
                </button>
              );
            })}
          </div>
        </div>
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
          gridClassName ?? 'max-h-56 grid-cols-[repeat(auto-fill,minmax(48px,1fr))]',
        )}
      >
        {visibleIndices.map((idx) => {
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
                'flex aspect-square w-full items-center justify-center rounded-xl transition-all focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[rgb(var(--accent))]',
                selected
                  ? 'ring-2 ring-[rgb(var(--accent))] ring-offset-1 ring-offset-[rgb(var(--panel))]'
                  : 'opacity-90 hover:opacity-100 hover:brightness-110',
              )}
            >
              <BotAvatar icon={icon} sizeClass="h-full w-full" className="border-0" />
            </button>
          );
        })}
      </div>
    </div>
  );
}
