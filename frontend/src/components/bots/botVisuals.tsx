import { Bot, Compass, Shield, Sparkles, Terminal, Zap, type LucideIcon } from 'lucide-react';
import type { BotView } from '../../api/bots';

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

export interface BotStatusDotInfo {
  className: string;
  label: string;
}

/** Corner status dot: amber attention > purple working > green unread. */
export function botStatusDot(bot: Pick<BotView, 'status' | 'unread' | 'attention'>): BotStatusDotInfo | null {
  if (bot.attention) {
    return {
      className: 'bg-warn',
      label: bot.attention === 'permission' ? 'Needs permission' : 'Needs answer',
    };
  }
  if (bot.status === 'running') {
    return { className: 'bg-accent pulse-dot', label: 'Working' };
  }
  if (bot.unread) {
    return { className: 'bg-success', label: 'Unread reply' };
  }
  return null;
}

export function botStatusLabel(bot: Pick<BotView, 'status' | 'unread' | 'attention'>): string {
  if (bot.attention === 'permission') return 'needs permission';
  if (bot.attention === 'question') return 'needs input';
  if (bot.status === 'running') return 'working';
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
