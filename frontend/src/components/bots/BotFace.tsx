import { clsx } from 'clsx';
import type { BotView } from '../../api/bots';
import { BotAvatar } from './BotAvatar';
import type { botPresence } from './botRowModel';
import { botAvatarMood, compactingLabel } from './botVisuals';

/** A bot's avatar with its activity border and attention or unread ring. */
export function BotFace({
  bot,
  presence,
  runningManagedCount,
  sizeClass,
  roundedClass,
}: {
  bot: BotView;
  presence: ReturnType<typeof botPresence>;
  runningManagedCount: number;
  sizeClass: string;
  roundedClass?: string;
}) {
  const { compacting, notice, borderClass } = presence;
  return (
    <span className={clsx('flex shrink-0 items-center justify-center', sizeClass, borderClass)}>
      <BotAvatar
        icon={bot.icon}
        sizeClass="h-full w-full"
        roundedClass={roundedClass}
        compacting={compacting}
        compactingLabel={compactingLabel(bot)}
        mood={botAvatarMood(bot, runningManagedCount, compacting)}
        className={clsx(
          borderClass && 'border-transparent',
          notice === 'attention' && 'border-warn/80 ring-2 ring-warn/80 bot-attention-ring',
          notice === 'unread' && 'border-success/80 ring-2 ring-success/80 bot-unread-ring',
        )}
      />
    </span>
  );
}
