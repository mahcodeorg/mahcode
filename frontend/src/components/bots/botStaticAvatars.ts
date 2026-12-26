import {
  Anchor,
  BookOpen,
  Bot,
  Brain,
  Camera,
  Code2,
  Coffee,
  Compass,
  Cpu,
  Database,
  Feather,
  Flame,
  FlaskConical,
  Gem,
  Globe,
  Heart,
  Layers,
  Leaf,
  Music,
  Orbit,
  Palette,
  Rocket,
  Shield,
  Sparkles,
  Star,
  Terminal,
  Wrench,
  Zap,
  type LucideIcon,
} from 'lucide-react';
import type { CSSProperties } from 'react';

export interface BotFlatIconAvatar {
  kind: 'icon';
  slug: string;
  /** Canonical persisted icon id (`icon:<slug>`). */
  id: string;
  label: string;
  Icon: LucideIcon;
  /** Dark tinted tile background color (CSS color). */
  bg: string;
  /** Subtle inner tile border color (CSS color). */
  border: string;
  /** Icon stroke color (CSS color). */
  fg: string;
  /** Subtle radial tint behind the icon for crisp depth. */
  glow: string;
}

export interface BotBackdropAvatar {
  kind: 'backdrop';
  slug: string;
  /** Canonical persisted icon id (`backdrop:<slug>`). */
  id: string;
  label: string;
  /** Full CSS `background` value (layered gradients / subtle geometry). */
  background: string;
  /** Optional CSS `backgroundSize` when using geometric patterns. */
  backgroundSize?: string;
  /** Optional subtle border tint matching the palette. */
  border: string;
}

interface FlatIconSeed {
  slug: string;
  label: string;
  Icon: LucideIcon;
  hue: string;
  bg: string;
  border: string;
  fg: string;
  glow: string;
}

const FLAT_ICON_SEEDS: readonly FlatIconSeed[] = [
  { slug: 'terminal', label: 'Terminal', Icon: Terminal, hue: 'emerald', bg: '#0f1c18', border: 'rgba(52,211,153,0.28)', fg: '#6ee7b7', glow: 'rgba(16,185,129,0.22)' },
  { slug: 'code', label: 'Code', Icon: Code2, hue: 'sky', bg: '#0f1822', border: 'rgba(56,189,248,0.28)', fg: '#7dd3fc', glow: 'rgba(14,165,233,0.22)' },
  { slug: 'cpu', label: 'CPU', Icon: Cpu, hue: 'indigo', bg: '#131626', border: 'rgba(129,140,248,0.28)', fg: '#a5b4fc', glow: 'rgba(99,102,241,0.22)' },
  { slug: 'bot', label: 'Bot', Icon: Bot, hue: 'violet', bg: '#181426', border: 'rgba(167,139,250,0.28)', fg: '#c4b5fd', glow: 'rgba(139,92,246,0.24)' },
  { slug: 'sparkles', label: 'Sparkles', Icon: Sparkles, hue: 'amber', bg: '#1f1a11', border: 'rgba(251,191,36,0.28)', fg: '#fcd34d', glow: 'rgba(245,158,11,0.22)' },
  { slug: 'brain', label: 'Brain', Icon: Brain, hue: 'pink', bg: '#21131d', border: 'rgba(244,114,182,0.28)', fg: '#f9a8d4', glow: 'rgba(236,72,153,0.22)' },
  { slug: 'compass', label: 'Compass', Icon: Compass, hue: 'teal', bg: '#0e1d1e', border: 'rgba(45,212,191,0.28)', fg: '#5eead4', glow: 'rgba(20,184,166,0.22)' },
  { slug: 'shield', label: 'Shield', Icon: Shield, hue: 'blue', bg: '#101827', border: 'rgba(96,165,250,0.28)', fg: '#93c5fd', glow: 'rgba(59,130,246,0.22)' },
  { slug: 'zap', label: 'Zap', Icon: Zap, hue: 'yellow', bg: '#1e1c0f', border: 'rgba(250,204,21,0.28)', fg: '#fde047', glow: 'rgba(234,179,8,0.20)' },
  { slug: 'wrench', label: 'Wrench', Icon: Wrench, hue: 'slate', bg: '#15181f', border: 'rgba(148,163,184,0.28)', fg: '#cbd5e1', glow: 'rgba(148,163,184,0.18)' },
  { slug: 'palette', label: 'Palette', Icon: Palette, hue: 'fuchsia', bg: '#1e1324', border: 'rgba(232,121,249,0.28)', fg: '#f0abfc', glow: 'rgba(217,70,239,0.22)' },
  { slug: 'book', label: 'Book', Icon: BookOpen, hue: 'orange', bg: '#211711', border: 'rgba(251,146,60,0.28)', fg: '#fdba74', glow: 'rgba(249,115,22,0.22)' },
  { slug: 'rocket', label: 'Rocket', Icon: Rocket, hue: 'rose', bg: '#221318', border: 'rgba(251,113,133,0.28)', fg: '#fda4af', glow: 'rgba(244,63,94,0.22)' },
  { slug: 'flask', label: 'Flask', Icon: FlaskConical, hue: 'lime', bg: '#141e11', border: 'rgba(163,230,53,0.28)', fg: '#bef264', glow: 'rgba(132,204,22,0.20)' },
  { slug: 'database', label: 'Database', Icon: Database, hue: 'cyan', bg: '#0e1b22', border: 'rgba(34,211,238,0.28)', fg: '#67e8f9', glow: 'rgba(6,182,212,0.22)' },
  { slug: 'globe', label: 'Globe', Icon: Globe, hue: 'sky', bg: '#0e1924', border: 'rgba(56,189,248,0.28)', fg: '#bae6fd', glow: 'rgba(2,132,199,0.24)' },
  { slug: 'flame', label: 'Flame', Icon: Flame, hue: 'orange', bg: '#22140f', border: 'rgba(249,115,22,0.32)', fg: '#fb923c', glow: 'rgba(234,88,12,0.24)' },
  { slug: 'leaf', label: 'Leaf', Icon: Leaf, hue: 'green', bg: '#101d14', border: 'rgba(74,222,128,0.28)', fg: '#86efac', glow: 'rgba(34,197,94,0.22)' },
  { slug: 'music', label: 'Music', Icon: Music, hue: 'violet', bg: '#171324', border: 'rgba(192,132,252,0.28)', fg: '#d8b4fe', glow: 'rgba(168,85,247,0.22)' },
  { slug: 'camera', label: 'Camera', Icon: Camera, hue: 'zinc', bg: '#16171c', border: 'rgba(161,161,170,0.28)', fg: '#e4e4e7', glow: 'rgba(113,113,122,0.22)' },
  { slug: 'feather', label: 'Feather', Icon: Feather, hue: 'teal', bg: '#101b1b', border: 'rgba(94,234,212,0.26)', fg: '#99f6e4', glow: 'rgba(45,212,191,0.20)' },
  { slug: 'layers', label: 'Layers', Icon: Layers, hue: 'indigo', bg: '#121524', border: 'rgba(165,180,252,0.26)', fg: '#c7d2fe', glow: 'rgba(99,102,241,0.22)' },
  { slug: 'orbit', label: 'Orbit', Icon: Orbit, hue: 'blue', bg: '#0f1626', border: 'rgba(96,165,250,0.28)', fg: '#a5b4fc', glow: 'rgba(59,130,246,0.24)' },
  { slug: 'gem', label: 'Gem', Icon: Gem, hue: 'cyan', bg: '#101b24', border: 'rgba(103,232,249,0.28)', fg: '#a5f3fc', glow: 'rgba(34,211,238,0.22)' },
  { slug: 'anchor', label: 'Anchor', Icon: Anchor, hue: 'slate', bg: '#111820', border: 'rgba(125,211,252,0.24)', fg: '#94a3b8', glow: 'rgba(56,189,248,0.18)' },
  { slug: 'star', label: 'Star', Icon: Star, hue: 'amber', bg: '#1d1912', border: 'rgba(252,211,77,0.28)', fg: '#fde68a', glow: 'rgba(245,158,11,0.22)' },
  { slug: 'coffee', label: 'Coffee', Icon: Coffee, hue: 'stone', bg: '#1c1613', border: 'rgba(214,173,138,0.28)', fg: '#e7c6a5', glow: 'rgba(180,120,76,0.22)' },
  { slug: 'heart', label: 'Heart', Icon: Heart, hue: 'rose', bg: '#22121a', border: 'rgba(251,113,133,0.30)', fg: '#fda4af', glow: 'rgba(225,29,72,0.24)' },
];

export const BOT_FLAT_ICON_AVATARS: readonly BotFlatIconAvatar[] = FLAT_ICON_SEEDS.map((seed) => ({
  kind: 'icon',
  slug: seed.slug,
  id: `icon:${seed.slug}`,
  label: seed.label,
  Icon: seed.Icon,
  bg: seed.bg,
  border: seed.border,
  fg: seed.fg,
  glow: seed.glow,
}));

export const BOT_BACKDROP_AVATARS: readonly BotBackdropAvatar[] = [
  {
    kind: 'backdrop',
    slug: 'aurora',
    id: 'backdrop:aurora',
    label: 'Aurora',
    background:
      'radial-gradient(circle at 20% 25%, rgba(52,211,153,0.85) 0%, transparent 55%), radial-gradient(circle at 80% 30%, rgba(56,189,248,0.75) 0%, transparent 58%), radial-gradient(circle at 55% 85%, rgba(167,139,250,0.8) 0%, transparent 60%), linear-gradient(135deg, #0b1320 0%, #10192b 100%)',
    border: 'rgba(52,211,153,0.32)',
  },
  {
    kind: 'backdrop',
    slug: 'ocean',
    id: 'backdrop:ocean',
    label: 'Ocean',
    background:
      'radial-gradient(circle at 75% 20%, rgba(103,232,249,0.68) 0%, transparent 52%), radial-gradient(circle at 20% 80%, rgba(37,99,235,0.85) 0%, transparent 60%), linear-gradient(160deg, #082032 0%, #0b3c5d 52%, #071b2d 100%)',
    border: 'rgba(56,189,248,0.32)',
  },
  {
    kind: 'backdrop',
    slug: 'ember',
    id: 'backdrop:ember',
    label: 'Ember',
    background:
      'radial-gradient(circle at 28% 72%, rgba(249,115,22,0.85) 0%, transparent 56%), radial-gradient(circle at 78% 22%, rgba(244,63,94,0.72) 0%, transparent 54%), linear-gradient(145deg, #1d0e11 0%, #3b1718 55%, #170b0f 100%)',
    border: 'rgba(251,146,60,0.32)',
  },
  {
    kind: 'backdrop',
    slug: 'midnight',
    id: 'backdrop:midnight',
    label: 'Midnight',
    background:
      'radial-gradient(circle at 65% 25%, rgba(99,102,241,0.58) 0%, transparent 52%), radial-gradient(circle at 25% 75%, rgba(30,58,138,0.85) 0%, transparent 62%), linear-gradient(135deg, #090c18 0%, #111831 55%, #070a14 100%)',
    border: 'rgba(129,140,248,0.3)',
  },
  {
    kind: 'backdrop',
    slug: 'sunset',
    id: 'backdrop:sunset',
    label: 'Sunset',
    background:
      'radial-gradient(circle at 50% 18%, rgba(251,191,36,0.78) 0%, transparent 48%), radial-gradient(circle at 20% 65%, rgba(244,114,182,0.68) 0%, transparent 56%), linear-gradient(180deg, #3c1c42 0%, #b4435d 52%, #e07a3f 100%)',
    border: 'rgba(251,191,36,0.32)',
  },
  {
    kind: 'backdrop',
    slug: 'forest',
    id: 'backdrop:forest',
    label: 'Forest',
    background:
      'radial-gradient(circle at 30% 25%, rgba(74,222,128,0.52) 0%, transparent 55%), radial-gradient(circle at 75% 75%, rgba(16,185,129,0.55) 0%, transparent 55%), linear-gradient(155deg, #0a1912 0%, #123124 55%, #08130e 100%)',
    border: 'rgba(74,222,128,0.3)',
  },
  {
    kind: 'backdrop',
    slug: 'lavender',
    id: 'backdrop:lavender',
    label: 'Lavender',
    background:
      'radial-gradient(circle at 25% 25%, rgba(216,180,254,0.78) 0%, transparent 52%), radial-gradient(circle at 78% 72%, rgba(129,140,248,0.72) 0%, transparent 58%), linear-gradient(140deg, #1d1532 0%, #372863 55%, #161126 100%)',
    border: 'rgba(192,132,252,0.32)',
  },
  {
    kind: 'backdrop',
    slug: 'copper',
    id: 'backdrop:copper',
    label: 'Copper',
    background:
      'radial-gradient(circle at 25% 30%, rgba(251,191,132,0.62) 0%, transparent 50%), radial-gradient(circle at 80% 80%, rgba(180,83,9,0.75) 0%, transparent 58%), linear-gradient(145deg, #1c130e 0%, #4d2c1b 55%, #1a100c 100%)',
    border: 'rgba(217,119,6,0.34)',
  },
  {
    kind: 'backdrop',
    slug: 'prism',
    id: 'backdrop:prism',
    label: 'Prism',
    background:
      'conic-gradient(from 210deg at 50% 50%, #38bdf8, #818cf8, #e879f9, #fb7185, #fbbf24, #34d399, #38bdf8)',
    border: 'rgba(255,255,255,0.22)',
  },
  {
    kind: 'backdrop',
    slug: 'slate',
    id: 'backdrop:slate',
    label: 'Slate',
    background:
      'linear-gradient(135deg, rgba(255,255,255,0.06) 25%, transparent 25%), linear-gradient(225deg, rgba(255,255,255,0.05) 25%, transparent 25%), linear-gradient(145deg, #1e293b 0%, #334155 55%, #0f172a 100%)',
    backgroundSize: '20px 20px, 20px 20px, 100% 100%',
    border: 'rgba(148,163,184,0.3)',
  },
  {
    kind: 'backdrop',
    slug: 'obsidian',
    id: 'backdrop:obsidian',
    label: 'Obsidian',
    background:
      'radial-gradient(circle at 30% 25%, rgba(255,255,255,0.14) 0%, transparent 48%), repeating-linear-gradient(-45deg, rgba(255,255,255,0.03) 0px, rgba(255,255,255,0.03) 2px, transparent 2px, transparent 10px), linear-gradient(145deg, #121318 0%, #1c1f27 52%, #090a0e 100%)',
    border: 'rgba(161,161,170,0.24)',
  },
  {
    kind: 'backdrop',
    slug: 'mint-glow',
    id: 'backdrop:mint-glow',
    label: 'Mint Glow',
    background:
      'radial-gradient(circle at 50% 30%, rgba(110,231,183,0.75) 0%, transparent 52%), radial-gradient(circle at 20% 80%, rgba(45,212,191,0.58) 0%, transparent 55%), linear-gradient(155deg, #0b1c1a 0%, #134039 58%, #091716 100%)',
    border: 'rgba(94,234,212,0.32)',
  },
  {
    kind: 'backdrop',
    slug: 'rose-quartz',
    id: 'backdrop:rose-quartz',
    label: 'Rose Quartz',
    background:
      'radial-gradient(circle at 72% 28%, rgba(253,164,175,0.76) 0%, transparent 54%), radial-gradient(circle at 24% 78%, rgba(244,114,182,0.62) 0%, transparent 58%), linear-gradient(150deg, #27131d 0%, #57253a 55%, #1c0f16 100%)',
    border: 'rgba(251,113,133,0.34)',
  },
  {
    kind: 'backdrop',
    slug: 'cobalt',
    id: 'backdrop:cobalt',
    label: 'Cobalt',
    background:
      'radial-gradient(circle at 30% 25%, rgba(96,165,250,0.72) 0%, transparent 52%), repeating-radial-gradient(circle at 80% 80%, rgba(147,197,253,0.12) 0px, rgba(147,197,253,0.12) 1px, transparent 1px, transparent 12px), linear-gradient(145deg, #0b1938 0%, #1d4ed8 58%, #0b1530 100%)',
    border: 'rgba(96,165,250,0.34)',
  },
  {
    kind: 'backdrop',
    slug: 'solar',
    id: 'backdrop:solar',
    label: 'Solar',
    background:
      'radial-gradient(circle at 50% 40%, rgba(253,224,71,0.82) 0%, rgba(249,115,22,0.55) 45%, transparent 72%), linear-gradient(150deg, #24140a 0%, #6d2817 55%, #1b0f08 100%)',
    border: 'rgba(251,191,36,0.34)',
  },
];

const FLAT_ICON_BY_SLUG = new Map<string, BotFlatIconAvatar>(
  BOT_FLAT_ICON_AVATARS.map((item) => [item.slug, item]),
);

const BACKDROP_BY_SLUG = new Map<string, BotBackdropAvatar>(
  BOT_BACKDROP_AVATARS.map((item) => [item.slug, item]),
);

export function findFlatIconAvatar(icon: string): BotFlatIconAvatar | null {
  const trimmed = icon.trim();
  if (!trimmed.startsWith('icon:')) return null;
  return FLAT_ICON_BY_SLUG.get(trimmed.slice('icon:'.length)) ?? null;
}

export function findBackdropAvatar(icon: string): BotBackdropAvatar | null {
  const trimmed = icon.trim();
  if (!trimmed.startsWith('backdrop:')) return null;
  return BACKDROP_BY_SLUG.get(trimmed.slice('backdrop:'.length)) ?? null;
}

export function isStaticBotAvatar(icon: string): boolean {
  return findFlatIconAvatar(icon) !== null || findBackdropAvatar(icon) !== null;
}

export function flatIconTileStyle(item: BotFlatIconAvatar): CSSProperties {
  return {
    backgroundColor: item.bg,
    backgroundImage: `radial-gradient(circle at 50% 35%, ${item.glow}, transparent 72%)`,
    borderColor: item.border,
    color: item.fg,
  };
}

export function backdropTileStyle(item: BotBackdropAvatar): CSSProperties {
  return {
    background: item.background,
    backgroundSize: item.backgroundSize,
    borderColor: item.border,
  };
}
