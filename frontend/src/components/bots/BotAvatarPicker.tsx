import { clsx } from 'clsx';
import { Shuffle } from 'lucide-react';
import { useMemo, useState } from 'react';
import { CHARACTERS_3D } from '../avatar3d/catalog';
import { Character3dChoices } from '../avatar3d/Character3dChoices';
import { BotAvatar } from './BotAvatar';
import {
  BOT_ANIMATED_AVATARS,
  BOT_AVATAR_FIRST_ID,
  BOT_BACKDROP_AVATARS,
  BOT_FLAT_ICON_AVATARS,
  resolveBotAvatarDisplay,
} from './botVisuals';

export type BotAvatarFilter = 'all' | 'robot' | 'animal' | 'icon' | 'backdrop' | '3d';

export interface BotAvatarFilterOption {
  id: BotAvatarFilter;
  label: string;
  count: number;
}

export interface BotAvatarPickerItem {
  id: string;
  slug: string;
  label: string;
  category: 'robot' | 'animal' | 'icon' | 'backdrop' | '3d';
}

export function listBotAvatarItems(threeD = false): BotAvatarPickerItem[] {
  const animated: BotAvatarPickerItem[] = BOT_ANIMATED_AVATARS.map((item, idx) => ({
    id: `avatar:${BOT_AVATAR_FIRST_ID + idx}`,
    slug: item.slug,
    label: item.label,
    category: item.category,
  }));
  const icons: BotAvatarPickerItem[] = BOT_FLAT_ICON_AVATARS.map((item) => ({
    id: item.id,
    slug: item.slug,
    label: item.label,
    category: 'icon',
  }));
  const backdrops: BotAvatarPickerItem[] = BOT_BACKDROP_AVATARS.map((item) => ({
    id: item.id,
    slug: item.slug,
    label: item.label,
    category: 'backdrop',
  }));
  const threeDItems: BotAvatarPickerItem[] =
    threeD
      ? CHARACTERS_3D.map((item) => ({
          id: item.icon,
          slug: item.id,
          label: item.name,
          category: '3d',
        }))
      : [];
  return [...animated, ...icons, ...backdrops, ...threeDItems];
}

export function filterBotAvatarItems(
  filter: BotAvatarFilter,
  threeD = false,
): BotAvatarPickerItem[] {
  const all = listBotAvatarItems(threeD);
  if (filter === 'all') return all;
  return all.filter((item) => item.category === filter);
}

export function botAvatarFilterOptions(threeD = false): BotAvatarFilterOption[] {
  const robots = BOT_ANIMATED_AVATARS.filter((a) => a.category === 'robot').length;
  const animals = BOT_ANIMATED_AVATARS.filter((a) => a.category === 'animal').length;
  const icons = BOT_FLAT_ICON_AVATARS.length;
  const backdrops = BOT_BACKDROP_AVATARS.length;
  const threeDCount = threeD ? CHARACTERS_3D.length : 0;
  const total = robots + animals + icons + backdrops + threeDCount;

  const options: BotAvatarFilterOption[] = [
    { id: 'all', label: 'All', count: total },
    { id: 'robot', label: 'Robots', count: robots },
    { id: 'animal', label: 'Animals', count: animals },
    { id: 'icon', label: 'Flat Icons', count: icons },
    { id: 'backdrop', label: 'Backdrops', count: backdrops },
  ];
  if (threeD) {
    options.push({ id: '3d', label: '3D', count: threeDCount });
  }
  return options;
}

export interface BotAvatarPickerProps {
  value: string;
  onChange: (icon: string) => void;
  className?: string;
  gridClassName?: string;
  /** Also offer the 3D characters (personal bots only). */
  threeD?: boolean;
  /** Optional controlled initial category filter (defaults to `'all'`). */
  defaultCategory?: BotAvatarFilter;
  /** Optional flag to expand the browser to fill its parent flex column. */
  fillHeight?: boolean;
}

/**
 * Categorized grid picker for animated robots, animated animals, static flat
 * icons, static backdrops, and (for personal bots) 3D characters.
 * Previews stay calm (`animate={false} idlePoses={false}`) while browsing.
 */
export function BotAvatarPicker({
  value,
  onChange,
  className,
  gridClassName,
  threeD = false,
  defaultCategory = 'all',
  fillHeight = false,
}: BotAvatarPickerProps) {
  const resolvedDefault: BotAvatarFilter =
    !threeD && defaultCategory === '3d' ? 'all' : defaultCategory;
  const [activeCategory, setActiveCategory] = useState<BotAvatarFilter>(resolvedDefault);
  const effectiveCategory: BotAvatarFilter = !threeD && activeCategory === '3d' ? 'all' : activeCategory;

  const selected = resolveBotAvatarDisplay(value);
  const filterOptions = useMemo(() => botAvatarFilterOptions(threeD), [threeD]);
  const poolForCategory = useMemo(
    () => filterBotAvatarItems(effectiveCategory, threeD),
    [effectiveCategory, threeD],
  );
  const gridItems = useMemo(
    () => poolForCategory.filter((item) => item.category !== '3d'),
    [poolForCategory],
  );

  const pickRandom = () => {
    if (poolForCategory.length === 0) return;
    const currentIndex = poolForCategory.findIndex((item) => item.id === selected.id);
    let pickOffset = Math.floor(Math.random() * poolForCategory.length);
    if (pickOffset === currentIndex && poolForCategory.length > 1) {
      pickOffset = (pickOffset + 1) % poolForCategory.length;
    }
    const chosen = poolForCategory[pickOffset];
    if (chosen) onChange(chosen.id);
  };

  return (
    <div
      className={clsx(
        'flex flex-col gap-2.5',
        fillHeight && 'min-h-0 flex-1',
        className,
      )}
    >
      <div className="flex shrink-0 flex-wrap items-center justify-between gap-2">
        <div
          role="tablist"
          aria-label="Avatar categories"
          className="flex flex-wrap items-center gap-1.5"
        >
          {filterOptions.map((option) => {
            const isActive = effectiveCategory === option.id;
            return (
              <button
                key={option.id}
                type="button"
                role="tab"
                aria-selected={isActive}
                onClick={() => setActiveCategory(option.id)}
                className={clsx(
                  'inline-flex items-center gap-1.5 rounded-full px-3 py-1 text-[12px] font-medium transition-all focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[rgb(var(--accent))]',
                  isActive
                    ? 'bg-accent text-accent-fg shadow-xs'
                    : 'bg-fg/[0.045] text-muted ring-1 ring-fg/[0.07] hover:bg-fg/[0.08] hover:text-fg',
                )}
              >
                <span>{option.label}</span>
                <span
                  className={clsx(
                    'rounded-full px-1.5 py-0.25 text-[10px] tabular-nums leading-tight',
                    isActive
                      ? 'bg-black/15 text-accent-fg/95'
                      : 'bg-fg/[0.07] text-faint',
                  )}
                >
                  {option.count}
                </span>
              </button>
            );
          })}
        </div>

        <div className="flex items-center gap-2">
          <span className="hidden text-[11px] font-medium text-muted sm:inline">
            {selected.label}
          </span>
          <button
            type="button"
            onClick={pickRandom}
            disabled={poolForCategory.length === 0}
            className="inline-flex shrink-0 items-center gap-1.5 rounded-full bg-fg/[0.045] px-2.5 py-1 text-[11.5px] font-medium text-muted ring-1 ring-fg/[0.07] transition-colors hover:bg-fg/[0.09] hover:text-fg focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[rgb(var(--accent))] disabled:opacity-40"
          >
            <Shuffle className="h-3 w-3" aria-hidden />
            Random
          </button>
        </div>
      </div>

      {effectiveCategory === '3d' ? (
        <div
          className={clsx(
            'scroll-thin overflow-y-auto rounded-xl border border-border/60 bg-surface/60 p-3',
            fillHeight ? 'min-h-0 flex-1' : 'max-h-72',
          )}
        >
          <Character3dChoices value={value} onChange={onChange} showFooterLabel={false} />
        </div>
      ) : (
        <div
          className={clsx(
            'scroll-thin overflow-y-auto rounded-xl border border-border/60 bg-surface/60 p-2.5',
            fillHeight && 'min-h-0 flex-1',
            gridClassName ?? (fillHeight ? '' : 'max-h-72'),
          )}
        >
          {threeD && effectiveCategory === 'all' && CHARACTERS_3D.length > 0 ? (
            <div className="mb-3 border-b border-border/50 pb-3">
              <Character3dChoices value={value} onChange={onChange} showFooterLabel />
            </div>
          ) : null}

          <div
            role="radiogroup"
            aria-label="Bot avatar"
            className="grid grid-cols-[repeat(auto-fill,minmax(72px,1fr))] content-start gap-2"
          >
            {gridItems.map((item) => {
              const isSelected = selected.id === item.id;
              return (
                <button
                  key={item.id}
                  type="button"
                  role="radio"
                  aria-checked={isSelected}
                  aria-label={item.label}
                  title={item.label}
                  onClick={() => onChange(item.id)}
                  className={clsx(
                    'bot-avatar-host flex aspect-square w-full items-center justify-center rounded-xl transition-all focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[rgb(var(--accent))]',
                    isSelected
                      ? 'ring-2 ring-[rgb(var(--accent))] ring-offset-1 ring-offset-[rgb(var(--panel))]'
                      : 'opacity-92 hover:opacity-100 hover:brightness-110',
                  )}
                >
                  <BotAvatar
                    icon={item.id}
                    sizeClass="h-full w-full"
                    className={item.category === 'icon' || item.category === 'backdrop' ? undefined : 'border-0'}
                    animate={false}
                    idlePoses={false}
                  />
                </button>
              );
            })}
          </div>
        </div>
      )}
    </div>
  );
}
