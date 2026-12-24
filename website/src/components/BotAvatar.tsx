import type { CSSProperties } from 'react';
import type { Bot } from '../content/bots';

interface BotAvatarProps {
  bot: Bot;
  delaySeconds: number;
  /** Set for avatars that carry meaning; decorative ones stay hidden. */
  label?: string;
  style?: CSSProperties;
}

export function BotAvatar({ bot, delaySeconds, label, style }: BotAvatarProps) {
  return (
    <span
      className="bot"
      data-mood={bot.mood}
      style={style}
      role={label ? 'img' : undefined}
      aria-label={label}
      aria-hidden={label ? undefined : true}
    >
      <span
        className="bot__sprite"
        style={{
          backgroundImage: `url(${bot.src})`,
          animationDelay: `${-delaySeconds}s`,
        }}
      />
    </span>
  );
}
