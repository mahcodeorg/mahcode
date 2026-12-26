import { Bot, Compass, Shield, Sparkles, Terminal, Zap, type LucideIcon } from 'lucide-react';
import type { BotView } from '../../api/bots';
import type { SessionRecord } from '../../api/types';
import {
  BOT_ANIMATED_AVATARS,
  BOT_ANIMATED_AVATAR_COUNT,
  BOT_AVATAR_FIRST_ID,
  BOT_AVATAR_MOOD_FRAME,
  RETIRED_AVATAR_SPREAD,
  botAvatarMood,
  resolveBotAvatar,
  resolveBotAvatarDisplay,
  type BotAnimatedAvatarCategory,
  type BotAvatarDefinition,
  type BotAvatarDisplayMeta,
  type BotAvatarMood,
  type ResolvedBotAvatar,
} from './botAnimatedAvatars';
import {
  BOT_BACKDROP_AVATARS,
  BOT_FLAT_ICON_AVATARS,
  findBackdropAvatar,
  findFlatIconAvatar,
  isStaticBotAvatar,
  type BotBackdropAvatar,
  type BotFlatIconAvatar,
} from './botStaticAvatars';

export {
  BOT_ANIMATED_AVATARS,
  BOT_ANIMATED_AVATAR_COUNT,
  BOT_AVATAR_FIRST_ID,
  BOT_AVATAR_MOOD_FRAME,
  BOT_BACKDROP_AVATARS,
  BOT_FLAT_ICON_AVATARS,
  RETIRED_AVATAR_SPREAD,
  botAvatarMood,
  findBackdropAvatar,
  findFlatIconAvatar,
  isStaticBotAvatar,
  resolveBotAvatar,
  resolveBotAvatarDisplay,
  type BotAnimatedAvatarCategory,
  type BotAvatarDefinition,
  type BotAvatarDisplayMeta,
  type BotAvatarMood,
  type BotBackdropAvatar,
  type BotFlatIconAvatar,
  type ResolvedBotAvatar,
};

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
  bot: Pick<BotView, 'status' | 'unread' | 'attention' | 'access_waiting'>,
  compacting = false,
): BotAvatarNotice | null {
  if (compacting || bot.status === 'running') return null;
  if (bot.attention || bot.access_waiting) return 'attention';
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

/** What the bot is busy with while its history is being rewritten. */
export function compactingLabel(bot: Pick<BotView, 'summarizing'>): string {
  return bot.summarizing ? 'Summarizing' : 'Compacting…';
}

/** Corner status dot: compacting > amber attention > purple working > purple waiting > green unread. */
export function botStatusDot(
  bot: Pick<BotView, 'status' | 'unread' | 'attention' | 'compacting' | 'summarizing' | 'access_waiting' | 'quota_blocked'>,
  runningManagedCount = 0,
  compacting = false,
): BotStatusDotInfo | null {
  if (compacting || bot.compacting) {
    return {
      className: 'bg-accent',
      label: compactingLabel(bot),
      compacting: true,
    };
  }
  if (bot.access_waiting && !bot.attention) {
    return { className: 'bg-warn', label: 'asks for a folder' };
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
  if (bot.quota_blocked) {
    return { className: 'bg-warn', label: 'Quota limit' };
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
  bot: Pick<BotView, 'status' | 'unread' | 'attention' | 'compacting' | 'summarizing' | 'access_waiting' | 'quota_blocked'>,
  runningManagedCount = 0,
  compacting = false,
): string {
  if (compacting || bot.compacting) return compactingLabel(bot);
  if (bot.attention === 'permission') return 'needs permission';
  if (bot.attention === 'question') return 'needs input';
  if (bot.access_waiting) return 'asks for a folder';
  if (bot.status === 'running') return 'working';
  if (bot.quota_blocked) return 'quota limit';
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
