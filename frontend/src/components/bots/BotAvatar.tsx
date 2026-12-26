import { clsx } from 'clsx';
import { Loader2 } from 'lucide-react';
import type { CSSProperties } from 'react';
import './BotAvatar.css';
import {
  backdropTileStyle,
  findBackdropAvatar,
  findFlatIconAvatar,
  flatIconTileStyle,
} from './botStaticAvatars';
import {
  BOT_AVATAR_MOOD_FRAME,
  resolveBotAvatar,
  type BotAvatarMood,
} from './botVisuals';
import { useBotIdlePose } from './useBotIdlePose';

export interface BotAvatarProps {
  icon: string;
  sizeClass?: string;
  roundedClass?: string;
  className?: string;
  alt?: string;
  /** Shows an animated compacting ring and corner spinner badge on the avatar. */
  compacting?: boolean;
  /** What the badge is named while `compacting`. */
  compactingLabel?: string;
  /** Expression/motion mood for the animated robot avatar. */
  mood?: BotAvatarMood;
  /** Enable CSS motion and blinking (default true). */
  animate?: boolean;
  /** Let an idle robot glance through other poses now and then (default true). */
  idlePoses?: boolean;
}

/**
 * Square bot avatar rendered as:
 * - a static flat vector icon tile (`icon:<slug>`)
 * - a static gradient/geometric backdrop tile (`backdrop:<slug>`)
 * - an animated 6-frame strip (`avatar:200..`) or 3D character portrait (`3d:<id>`)
 * Retired static ids (`0..199`) and legacy/unknown values resolve automatically.
 */
export function BotAvatar({
  icon,
  sizeClass = 'h-12 w-12',
  roundedClass = 'rounded-xl',
  className,
  alt,
  compacting = false,
  compactingLabel = 'Compacting…',
  mood = 'idle',
  animate = true,
  idlePoses = true,
}: BotAvatarProps) {
  const flatIcon = findFlatIconAvatar(icon);
  const backdrop = flatIcon ? null : findBackdropAvatar(icon);
  const isStatic = flatIcon !== null || backdrop !== null;
  const resolved = resolveBotAvatar(icon);
  const pose = useBotIdlePose(!isStatic && idlePoses && animate && !compacting && mood === 'idle');
  const tileSizeClass = compacting ? 'h-full w-full' : sizeClass;

  let avatar: React.ReactElement;
  if (flatIcon) {
    const { Icon } = flatIcon;
    avatar = (
      <div
        role={alt ? 'img' : undefined}
        aria-label={alt}
        aria-hidden={alt ? undefined : true}
        data-compacting={compacting ? 'true' : undefined}
        data-bot-avatar-kind="icon"
        data-bot-animate="false"
        style={flatIconTileStyle(flatIcon)}
        className={clsx(
          'relative flex shrink-0 items-center justify-center overflow-hidden border transition-all',
          roundedClass,
          compacting
            ? 'border-accent ring-2 ring-accent/70 ring-offset-1 ring-offset-[rgb(var(--panel))] bot-compacting-ring'
            : '',
          tileSizeClass,
          className,
        )}
      >
        <Icon className="h-[52%] w-[52%] shrink-0" strokeWidth={1.9} aria-hidden />
        {compacting ? (
          <span
            aria-hidden
            className="pointer-events-none absolute inset-0 z-10 animate-pulse bg-accent/20"
          />
        ) : null}
      </div>
    );
  } else if (backdrop) {
    avatar = (
      <div
        role={alt ? 'img' : undefined}
        aria-label={alt}
        aria-hidden={alt ? undefined : true}
        data-compacting={compacting ? 'true' : undefined}
        data-bot-avatar-kind="backdrop"
        data-bot-animate="false"
        style={backdropTileStyle(backdrop)}
        className={clsx(
          'relative shrink-0 overflow-hidden border transition-all',
          roundedClass,
          compacting
            ? 'border-accent ring-2 ring-accent/70 ring-offset-1 ring-offset-[rgb(var(--panel))] bot-compacting-ring'
            : '',
          tileSizeClass,
          className,
        )}
      >
        {compacting ? (
          <span
            aria-hidden
            className="pointer-events-none absolute inset-0 z-10 animate-pulse bg-accent/20"
          />
        ) : null}
      </div>
    );
  } else {
    avatar = (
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
          data-bot-pose={pose ?? undefined}
          style={
            {
              backgroundImage: `url(${resolved.src})`,
              backgroundSize: '600% 100%',
              backgroundPosition: `${BOT_AVATAR_MOOD_FRAME[mood] * 20}% 0%`,
              backgroundRepeat: 'no-repeat',
              '--bot-anim-delay': `${-(resolved.index * 0.47).toFixed(2)}s`,
              '--bot-pose-frame': pose ? `${BOT_AVATAR_MOOD_FRAME[pose] * 20}%` : undefined,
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
    );
  }

  if (!compacting) return avatar;

  return (
    <div
      className={clsx('relative inline-flex shrink-0', sizeClass)}
      data-bot-compacting="true"
      title={compactingLabel}
    >
      {avatar}
      <span
        role="img"
        aria-label={compactingLabel}
        className="absolute -bottom-1 -right-1 z-20 flex h-5 w-5 items-center justify-center rounded-full border-2 border-[rgb(var(--panel))] bg-accent text-accent-fg shadow-sm"
      >
        <Loader2 className="h-3 w-3 animate-spin" aria-hidden />
      </span>
    </div>
  );
}
