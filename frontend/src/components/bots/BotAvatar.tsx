import { clsx } from 'clsx';
import { Loader2 } from 'lucide-react';
import { botAvatarStyle } from './botVisuals';

export interface BotAvatarProps {
  icon: string;
  sizeClass?: string;
  roundedClass?: string;
  className?: string;
  alt?: string;
  /** Shows an animated compacting ring and corner spinner badge on the avatar. */
  compacting?: boolean;
}

/**
 * Square robot avatar rendered from the 10×10 `bot-avatars.webp` sprite sheet.
 */
export function BotAvatar({
  icon,
  sizeClass = 'h-12 w-12',
  roundedClass = 'rounded-xl',
  className,
  alt,
  compacting = false,
}: BotAvatarProps) {
  const avatar = (
    <div
      role={alt ? 'img' : undefined}
      aria-label={alt}
      aria-hidden={alt ? undefined : true}
      data-compacting={compacting ? 'true' : undefined}
      style={botAvatarStyle(icon)}
      className={clsx(
        'relative shrink-0 overflow-hidden border bg-surface transition-all',
        roundedClass,
        compacting
          ? 'border-accent ring-2 ring-accent/70 ring-offset-1 ring-offset-[rgb(var(--panel))] bot-compacting-ring'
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

  if (!compacting) return avatar;

  return (
    <div
      className="relative inline-flex shrink-0"
      data-bot-compacting="true"
      title="Compacting…"
    >
      {avatar}
      <span
        role="img"
        aria-label="Compacting…"
        className="absolute -bottom-1 -right-1 flex h-5 w-5 items-center justify-center rounded-full border-2 border-[rgb(var(--panel))] bg-accent text-accent-fg shadow-sm"
      >
        <Loader2 className="h-3 w-3 animate-spin" aria-hidden />
      </span>
    </div>
  );
}
