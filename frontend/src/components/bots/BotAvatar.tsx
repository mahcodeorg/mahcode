import { clsx } from 'clsx';
import { botAvatarStyle } from './botVisuals';

export interface BotAvatarProps {
  icon: string;
  sizeClass?: string;
  className?: string;
  alt?: string;
  compacting?: boolean;
}

/**
 * Square robot avatar rendered from the 10×10 `bot-avatars.webp` sprite sheet.
 */
export function BotAvatar({
  icon,
  sizeClass = 'h-12 w-12',
  className,
  alt,
  compacting = false,
}: BotAvatarProps) {
  return (
    <div
      role={alt ? 'img' : undefined}
      aria-label={alt}
      aria-hidden={alt ? undefined : true}
      data-compacting={compacting ? 'true' : undefined}
      style={botAvatarStyle(icon)}
      className={clsx(
        'relative shrink-0 overflow-hidden rounded-xl border bg-surface transition-all',
        compacting
          ? 'border-accent/80 ring-2 ring-accent/50 ring-offset-1 ring-offset-[rgb(var(--panel))]'
          : 'border-border/60',
        sizeClass,
        className,
      )}
    >
      {compacting ? (
        <span
          aria-hidden
          className="pointer-events-none absolute inset-0 animate-pulse bg-accent/20"
        />
      ) : null}
    </div>
  );
}
