import { clsx } from 'clsx';
import { botAvatarStyle } from './botVisuals';

export interface BotAvatarProps {
  icon: string;
  sizeClass?: string;
  className?: string;
  alt?: string;
}

/**
 * Square robot avatar rendered from the 10×10 `bot-avatars.webp` sprite sheet.
 */
export function BotAvatar({
  icon,
  sizeClass = 'h-12 w-12',
  className,
  alt,
}: BotAvatarProps) {
  return (
    <div
      role={alt ? 'img' : undefined}
      aria-label={alt}
      aria-hidden={alt ? undefined : true}
      style={botAvatarStyle(icon)}
      className={clsx(
        'shrink-0 overflow-hidden rounded-xl border border-border/60 bg-surface',
        sizeClass,
        className,
      )}
    />
  );
}
