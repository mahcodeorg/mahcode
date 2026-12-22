import { clsx } from 'clsx';
import { Loader2 } from 'lucide-react';
import type { CSSProperties } from 'react';
import './BotAvatar.css';
import {
  BOT_AVATAR_MOOD_FRAME,
  BOT_STATIC_AVATAR_COUNT,
  botAvatarStyle,
  getAnimatedBotAvatar,
  parseBotAvatarIndex,
  type BotAvatarMood,
} from './botVisuals';

export interface BotAvatarProps {
  icon: string;
  sizeClass?: string;
  roundedClass?: string;
  className?: string;
  alt?: string;
  /** Shows an animated compacting ring and corner spinner badge on the avatar. */
  compacting?: boolean;
  /** Expression/motion mood for animated avatars (ignored for static tiles). */
  mood?: BotAvatarMood;
  /** Enable CSS motion and blinking for animated avatars (default true). */
  animate?: boolean;
}

/**
 * Square robot avatar rendered from the static 10×10 sprite sheets (`0..199`)
 * or from an animated 6-frame strip (`200..`).
 */
export function BotAvatar({
  icon,
  sizeClass = 'h-12 w-12',
  roundedClass = 'rounded-xl',
  className,
  alt,
  compacting = false,
  mood = 'idle',
  animate = true,
}: BotAvatarProps) {
  const animated = getAnimatedBotAvatar(icon);
  const tileSizeClass = compacting ? 'h-full w-full' : sizeClass;

  const avatar = animated ? (
    <div
      role={alt ? 'img' : undefined}
      aria-label={alt}
      aria-hidden={alt ? undefined : true}
      data-compacting={compacting ? 'true' : undefined}
      data-bot-mood={mood}
      data-bot-animate={animate ? 'true' : 'false'}
      className={clsx(
        'bot-avatar-animated relative shrink-0 overflow-hidden border transition-all',
        roundedClass,
        compacting
          ? 'border-accent ring-2 ring-accent/70 ring-offset-1 ring-offset-[rgb(var(--panel))] bot-compacting-ring'
          : 'border-border/60',
        tileSizeClass,
        className,
      )}
    >
      <span
        aria-hidden
        className="bot-avatar-sprite pointer-events-none absolute inset-0"
        style={
          {
            backgroundImage: `url(${animated.src})`,
            backgroundSize: '600% 100%',
            backgroundPosition: `${BOT_AVATAR_MOOD_FRAME[mood] * 20}% 0%`,
            backgroundRepeat: 'no-repeat',
            '--bot-anim-delay': `${-((parseBotAvatarIndex(icon) - BOT_STATIC_AVATAR_COUNT) * 0.47).toFixed(2)}s`,
          } as CSSProperties
        }
      />
      {compacting ? (
        <span
          aria-hidden
          className="pointer-events-none absolute inset-0 z-10 animate-pulse bg-accent/20"
        />
      ) : null}
    </div>
  ) : (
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
        tileSizeClass,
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
      className={clsx('relative inline-flex shrink-0', sizeClass)}
      data-bot-compacting="true"
      title="Compacting…"
    >
      {avatar}
      <span
        role="img"
        aria-label="Compacting…"
        className="absolute -bottom-1 -right-1 z-20 flex h-5 w-5 items-center justify-center rounded-full border-2 border-[rgb(var(--panel))] bg-accent text-accent-fg shadow-sm"
      >
        <Loader2 className="h-3 w-3 animate-spin" aria-hidden />
      </span>
    </div>
  );
}
