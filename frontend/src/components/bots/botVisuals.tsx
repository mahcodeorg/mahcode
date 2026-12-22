import { Bot, Compass, Shield, Sparkles, Terminal, Zap, type LucideIcon } from 'lucide-react';
import type { CSSProperties } from 'react';
import type { BotView } from '../../api/bots';
import type { SessionRecord } from '../../api/types';
import botAvatarsSprite from '../../assets/bot-avatars.webp';
import botAvatarsCyberSprite from '../../assets/bot-avatars-cyber.webp';
import {
  BOT_ANIMATED_AVATARS,
  BOT_ANIMATED_AVATAR_COUNT,
  BOT_AVATAR_MOOD_FRAME,
  BOT_STATIC_AVATAR_COUNT,
  botAvatarMood,
  type AnimatedBotAvatar,
  type BotAvatarMood,
} from './botAnimatedAvatars';

export {
  BOT_ANIMATED_AVATARS,
  BOT_ANIMATED_AVATAR_COUNT,
  BOT_AVATAR_MOOD_FRAME,
  BOT_STATIC_AVATAR_COUNT,
  botAvatarMood,
  type AnimatedBotAvatar,
  type BotAvatarMood,
};

export const BOT_AVATARS_PER_SHEET = 100;
export const BOT_AVATAR_COUNT = BOT_STATIC_AVATAR_COUNT + BOT_ANIMATED_AVATARS.length;
export const BOT_AVATAR_COLS = 10;
export const BOT_AVATAR_ROWS = 10;

const LEGACY_ICON_TO_AVATAR: Record<string, number> = {
  bot: 0,
  rocket: 3,
  broom: 6,
  shield: 1,
  spark: 11,
  wrench: 17,
  eye: 21,
  brain: 31,
};

/**
 * Resolve a bot's `icon` string to a tile index `0..BOT_AVATAR_COUNT-1`:
 * Robots (`0..99`), Cyber (`100..199`), and Animated (`200..`).
 * Supports `"avatar:<n>"`, bare integer `"<n>"`, and legacy icon names; falls
 * back to `0` for unknown or out-of-range values.
 */
export function parseBotAvatarIndex(icon: string): number {
  const trimmed = icon.trim();
  const raw = trimmed.startsWith('avatar:') ? trimmed.slice('avatar:'.length) : trimmed;
  if (/^\d+$/.test(raw)) {
    const parsed = Number.parseInt(raw, 10);
    if (Number.isInteger(parsed) && parsed >= 0 && parsed < BOT_AVATAR_COUNT) {
      return parsed;
    }
    return 0;
  }
  return LEGACY_ICON_TO_AVATAR[trimmed] ?? 0;
}

/** Return the animated avatar metadata for `icon`, or `null` for static avatars. */
export function getAnimatedBotAvatar(icon: string): AnimatedBotAvatar | null {
  const idx = parseBotAvatarIndex(icon);
  if (idx < BOT_STATIC_AVATAR_COUNT) return null;
  return BOT_ANIMATED_AVATARS[idx - BOT_STATIC_AVATAR_COUNT] ?? null;
}

/** Return `true` when `icon` resolves to one of the animated avatar strips. */
export function isAnimatedBotAvatar(icon: string): boolean {
  return getAnimatedBotAvatar(icon) !== null;
}

/**
 * Inline CSS sprite styles selecting one tile from the static 10×10 sprite
 * sheets (`0..99` Robots, `100..199` Cyber) or the idle frame of an animated
 * 6-frame strip (`200..`).
 */
export function botAvatarStyle(icon: string): CSSProperties {
  const idx = parseBotAvatarIndex(icon);
  const animated = idx >= BOT_STATIC_AVATAR_COUNT
    ? BOT_ANIMATED_AVATARS[idx - BOT_STATIC_AVATAR_COUNT]
    : undefined;
  if (animated) {
    return {
      backgroundImage: `url(${animated.src})`,
      backgroundSize: '600% 100%',
      backgroundPosition: '0% 0%',
      backgroundRepeat: 'no-repeat',
    };
  }
  const sprite = idx >= BOT_AVATARS_PER_SHEET ? botAvatarsCyberSprite : botAvatarsSprite;
  const local = idx % BOT_AVATARS_PER_SHEET;
  const row = Math.floor(local / BOT_AVATAR_COLS);
  const col = local % BOT_AVATAR_COLS;
  const x = (col / (BOT_AVATAR_COLS - 1)) * 100;
  const y = (row / (BOT_AVATAR_ROWS - 1)) * 100;
  return {
    backgroundImage: `url(${sprite})`,
    backgroundSize: `${BOT_AVATAR_COLS * 100}% ${BOT_AVATAR_ROWS * 100}%`,
    backgroundPosition: `${x}% ${y}%`,
    backgroundRepeat: 'no-repeat',
  };
}

export interface BotColorStyle {
  tint: string;
  text: string;
  ring: string;
  swatch: string;
  label: string;
}

export const BOT_COLOR_STYLES: Record<string, BotColorStyle> = {
  purple: {
    tint: 'bg-purple-500/15 border-purple-500/30',
    text: 'text-purple-400',
    ring: 'ring-purple-400/70',
    swatch: 'bg-purple-500',
    label: 'Purple',
  },
  blue: {
    tint: 'bg-blue-500/15 border-blue-500/30',
    text: 'text-blue-400',
    ring: 'ring-blue-400/70',
    swatch: 'bg-blue-500',
    label: 'Blue',
  },
  emerald: {
    tint: 'bg-emerald-500/15 border-emerald-500/30',
    text: 'text-emerald-400',
    ring: 'ring-emerald-400/70',
    swatch: 'bg-emerald-500',
    label: 'Emerald',
  },
  amber: {
    tint: 'bg-amber-500/15 border-amber-500/30',
    text: 'text-amber-400',
    ring: 'ring-amber-400/70',
    swatch: 'bg-amber-500',
    label: 'Amber',
  },
  rose: {
    tint: 'bg-rose-500/15 border-rose-500/30',
    text: 'text-rose-400',
    ring: 'ring-rose-400/70',
    swatch: 'bg-rose-500',
    label: 'Rose',
  },
  slate: {
    tint: 'bg-slate-500/15 border-slate-500/30',
    text: 'text-slate-300',
    ring: 'ring-slate-400/70',
    swatch: 'bg-slate-500',
    label: 'Slate',
  },
};

export const BOT_ICON_MAP: Record<string, LucideIcon> = {
  bot: Bot,
  shield: Shield,
  zap: Zap,
  compass: Compass,
  terminal: Terminal,
  sparkles: Sparkles,
};

const DEFAULT_COLOR_STYLE: BotColorStyle = {
  tint: 'bg-purple-500/15 border-purple-500/30',
  text: 'text-purple-400',
  ring: 'ring-purple-400/70',
  swatch: 'bg-purple-500',
  label: 'Purple',
};

export function botColorStyle(color: string): BotColorStyle {
  return BOT_COLOR_STYLES[color] ?? DEFAULT_COLOR_STYLE;
}

export function botInitials(name: string): string {
  const parts = name.trim().split(/\s+/).filter(Boolean);
  const first = parts[0];
  if (!first) return 'B';
  const second = parts[1];
  if (!second) return first.slice(0, 2).toUpperCase();
  return `${first[0] ?? ''}${second[0] ?? ''}`.toUpperCase();
}

export function BotGlyph({
  icon,
  name,
  className,
}: {
  icon: string;
  name: string;
  className?: string;
}) {
  const Icon = BOT_ICON_MAP[icon];
  if (Icon) return <Icon className={className} aria-hidden />;
  return (
    <span className="text-[11px] font-semibold leading-none" aria-hidden>
      {botInitials(name)}
    </span>
  );
}

export type BotActivityState = 'idle' | 'waiting' | 'running' | 'compacting';

export type BotAvatarNotice = 'attention' | 'unread';

/**
 * Returns the pulsing tile notice for an idle/finished bot that has pending
 * attention or unread messages. Returns `null` while running or compacting.
 */
export function botAvatarNotice(
  bot: Pick<BotView, 'status' | 'unread' | 'attention'>,
  compacting = false,
): BotAvatarNotice | null {
  if (compacting || bot.status === 'running') return null;
  if (bot.attention) return 'attention';
  if (bot.unread) return 'unread';
  return null;
}

export interface BotStatusDotInfo {
  className: string;
  label: string;
  compacting?: boolean;
}

/** Count active (non-archived, running) managed sessions owned by a parent. */
export function countRunningManagedSessions(
  managedSessions: readonly Pick<SessionRecord, 'status' | 'archived_at'>[],
): number {
  let count = 0;
  for (const session of managedSessions) {
    if (!session.archived_at && session.status === 'running') count += 1;
  }
  return count;
}

/**
 * Derive high-level activity state:
 * - `compacting` when the bot session is compacting
 * - `waiting` when attention is needed or the bot is idle with running managed sessions
 * - `running` when the bot itself is executing a turn
 * - `idle` otherwise
 */
export function botActivityState(
  bot: Pick<BotView, 'status' | 'compacting'> & { attention?: BotView['attention'] },
  runningManagedCount = 0,
  compacting = false,
): BotActivityState {
  if (compacting || bot.compacting) return 'compacting';
  if (bot.attention) return 'waiting';
  if (bot.status === 'running') return 'running';
  if (runningManagedCount > 0) return 'waiting';
  return 'idle';
}

/** CSS class for the animated border ring matching a bot's activity state. */
export function botActivityBorderClass(state: BotActivityState): string | null {
  if (state === 'running') return 'bot-border-active';
  if (state === 'waiting') return 'bot-border-waiting';
  return null;
}

/** Corner status dot: compacting > amber attention > purple working > purple waiting > green unread. */
export function botStatusDot(
  bot: Pick<BotView, 'status' | 'unread' | 'attention' | 'compacting'>,
  runningManagedCount = 0,
  compacting = false,
): BotStatusDotInfo | null {
  if (compacting || bot.compacting) {
    return {
      className: 'bg-accent',
      label: 'Compacting…',
      compacting: true,
    };
  }
  if (bot.attention) {
    return {
      className: bot.status === 'running' ? 'bg-warn' : 'bg-warn pulse-dot',
      label: bot.attention === 'permission' ? 'Needs permission' : 'Needs answer',
    };
  }
  if (bot.status === 'running') {
    return { className: 'bg-accent pulse-dot', label: 'Working' };
  }
  if (runningManagedCount > 0) {
    return {
      className: 'bg-accent/80 pulse-dot',
      label:
        runningManagedCount === 1
          ? 'Waiting on 1 session'
          : `Waiting on ${runningManagedCount} sessions`,
    };
  }
  if (bot.unread) {
    return { className: 'bg-success pulse-dot', label: 'Unread reply' };
  }
  return null;
}

export function botStatusLabel(
  bot: Pick<BotView, 'status' | 'unread' | 'attention' | 'compacting'>,
  runningManagedCount = 0,
  compacting = false,
): string {
  if (compacting || bot.compacting) return 'Compacting…';
  if (bot.attention === 'permission') return 'needs permission';
  if (bot.attention === 'question') return 'needs input';
  if (bot.status === 'running') return 'working';
  if (runningManagedCount > 0) {
    return runningManagedCount === 1
      ? 'waiting on 1 session'
      : `waiting on ${runningManagedCount} sessions`;
  }
  if (bot.status === 'faulted') return 'faulted';
  if (bot.unread) return 'unread';
  return 'idle';
}

export function formatTokenCount(tokens: number | null | undefined): string {
  if (tokens == null || !Number.isFinite(tokens)) return '0';
  if (tokens >= 1_000_000) return `${(tokens / 1_000_000).toFixed(1)}M`;
  if (tokens >= 1_000) return `${Math.round(tokens / 1_000)}k`;
  return String(Math.round(tokens));
}
