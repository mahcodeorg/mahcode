// Presentation helpers for the sidebar session card: provider family colours,
// gauge colour levels and the status pill tone.

import type { SessionRecord } from '../../api/types';
import type { GaugeLevel } from './sessionCardStats';

export type ModelFamily = 'claude' | 'gemini' | 'openai' | 'deepseek' | 'other' | 'neutral';

/** Map a model id (`anthropic/claude-opus-5-5`, `gpt-5`, ...) to a provider family. */
export function modelFamily(model: string | null | undefined): ModelFamily {
  if (!model) return 'neutral';
  const id = model.toLowerCase();
  if (/claude|anthropic|opus|sonnet|haiku/.test(id)) return 'claude';
  if (/gemini|google|gemma|antigravity/.test(id)) return 'gemini';
  if (/gpt|openai|codex|(^|[/\-_])o\d/.test(id)) return 'openai';
  if (/deepseek/.test(id)) return 'deepseek';
  if (/glm|qwen|kimi|moonshot|minimax|zhipu|mistral|llama|grok/.test(id)) return 'other';
  return 'neutral';
}

/** Fill class of the context gauge: brand purple, amber from 70%, red from 90%. */
export const GAUGE_FILL: Record<GaugeLevel, string> = {
  ok: 'bg-accent',
  warn: 'bg-warn',
  danger: 'bg-danger',
};

/** Percent text colour for each gauge level (warn uses the readable ink amber). */
export const GAUGE_TEXT: Record<GaugeLevel, string> = {
  ok: 'text-muted',
  warn: 'text-working-ink',
  danger: 'text-danger',
};

/** Soft coloured pill classes for a session status. */
export function statusPillClass(status: SessionRecord['status']): string {
  switch (status) {
    case 'running':
      return 'bg-accent/15 text-accent';
    case 'faulted':
      return 'bg-danger/15 text-danger';
    case 'completed':
      return 'bg-success/15 text-success';
    default:
      return 'bg-fg/8 text-muted';
  }
}

/** Shorten a long path in the middle, keeping the root and the last segments: `/home/…/deep/project`. */
export function middleTruncate(text: string, max: number): string {
  if (text.length <= max || max < 8) return text;
  const keepEnd = Math.ceil((max - 1) * 0.6);
  const keepStart = max - 1 - keepEnd;
  return `${text.slice(0, keepStart)}…${text.slice(text.length - keepEnd)}`;
}
