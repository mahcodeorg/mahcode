import type { CSSProperties } from 'react';
import {
  BOT_ASSETS,
  BOT_AVATAR_MOOD_FRAME,
  type BotAvatarMood,
  type BotSlug,
} from '../content/bots';

interface BotAvatarProps {
  slug: BotSlug;
  size?: number;
  mood?: BotAvatarMood;
  animate?: boolean;
  delaySeconds?: number;
  statusTone?: 'ok' | 'violet' | 'copper' | 'muted';
  alt?: string;
  className?: string;
}

export function BotAvatar({
  slug,
  size = 56,
  mood = 'idle',
  animate = true,
  delaySeconds = 0,
  statusTone,
  alt,
  className = '',
}: BotAvatarProps) {
  const asset = BOT_ASSETS[slug];
  const frame = BOT_AVATAR_MOOD_FRAME[mood];
  const positionX = `${frame * 20}%`;

  const containerStyle: CSSProperties = {
    width: size,
    height: size,
    borderRadius: Math.max(8, Math.round(size * 0.24)),
    ['--bot-anim-delay' as string]: `${delaySeconds}s`,
  };

  const spriteStyle: CSSProperties = {
    backgroundImage: `url(${asset.src})`,
    backgroundPosition: `${positionX} 0%`,
  };

  return (
    <span
      className={`bot-avatar ${className}`.trim()}
      data-bot-animate={animate ? 'true' : 'false'}
      data-bot-mood={mood}
      style={containerStyle}
      role="img"
      aria-label={alt ?? asset.label}
    >
      <span className="bot-avatar__sprite" style={spriteStyle} />
      {statusTone ? (
        <span
          className={`bot-avatar__dot bot-avatar__dot--${statusTone}`}
          aria-hidden="true"
        />
      ) : null}
    </span>
  );
}
