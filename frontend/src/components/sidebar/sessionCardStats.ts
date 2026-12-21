// Pure helpers behind the two-line sidebar session card and its hover panel.

import type { SessionRecord } from '../../api/types';
import { resolveContextWindow } from '../../session/contextTokens';
import { formatTokens, relativeTime } from '../../lib/format';

export type GaugeLevel = 'ok' | 'warn' | 'danger';

export const GAUGE_WARN_RATIO = 0.7;
export const GAUGE_DANGER_RATIO = 0.9;

export interface ContextGauge {
  /** Tokens of the latest model call, or null when unknown. */
  used: number | null;
  /** Model context window, or null when the catalog does not know it. */
  window: number | null;
  /** 0..1 fill; null when a percentage cannot be stated. */
  ratio: number | null;
  /** Whole-number percent, e.g. `42`; null when unknown. */
  percent: number | null;
  level: GaugeLevel;
  /** Always-visible part: `42%`, `84k` (window unknown) or `—`. */
  percentLabel: string;
  /** Optional extra: `84k/200k`; null when the percentage already is the whole story. */
  tokensLabel: string | null;
  /** Compact text for the card, e.g. `42% · 84k/200k`, `84k` or `—`. */
  label: string;
  /** Longer text for the hover panel. */
  detail: string;
}

function positive(n: number | null | undefined): number | null {
  return typeof n === 'number' && Number.isFinite(n) && n > 0 ? n : null;
}

export function gaugeLevel(ratio: number): GaugeLevel {
  if (ratio >= GAUGE_DANGER_RATIO) return 'danger';
  if (ratio >= GAUGE_WARN_RATIO) return 'warn';
  return 'ok';
}

/**
 * Context usage of a session. Mirrors the session pane's meter: a percentage
 * needs both numbers and never exceeds the window (otherwise it is not shown).
 */
export function contextGauge(
  contextTokens: number | null | undefined,
  contextWindow: number | null | undefined,
): ContextGauge {
  const used = positive(contextTokens);
  const window = positive(contextWindow);
  if (used !== null && window !== null && used <= window) {
    const ratio = used / window;
    const percent = Math.round(ratio * 100);
    return {
      used,
      window,
      ratio,
      percent,
      level: gaugeLevel(ratio),
      percentLabel: `${percent}%`,
      tokensLabel: `${formatTokens(used)}/${formatTokens(window)}`,
      label: `${percent}% · ${formatTokens(used)}/${formatTokens(window)}`,
      detail: `${percent}% of ${window.toLocaleString('en-US')} tokens (${used.toLocaleString('en-US')} used)`,
    };
  }
  if (used !== null && window !== null) {
    // Over the window anyway (stale catalog value): say so instead of "Unknown".
    return {
      used,
      window,
      ratio: 1,
      percent: null,
      level: 'danger',
      percentLabel: '>100%',
      tokensLabel: `${formatTokens(used)}/${formatTokens(window)}`,
      label: `>100% · ${formatTokens(used)}/${formatTokens(window)}`,
      detail: `Over the ${window.toLocaleString('en-US')} token window (${used.toLocaleString('en-US')} used)`,
    };
  }
  if (used !== null) {
    return {
      used,
      window,
      ratio: null,
      percent: null,
      level: 'ok',
      percentLabel: formatTokens(used),
      tokensLabel: null,
      label: formatTokens(used),
      detail: `${used.toLocaleString('en-US')} tokens (window unknown)`,
    };
  }
  return {
    used: null,
    window,
    ratio: null,
    percent: null,
    level: 'ok',
    percentLabel: '—',
    tokensLabel: null,
    label: 'ctx —',
    detail: window !== null ? `Unknown of ${window.toLocaleString('en-US')} tokens` : 'Unknown',
  };
}

/**
 * Short model label for the card: provider and vendor prefixes, date stamps and
 * effort suffixes dropped, e.g. `anthropic/claude-opus-5-5-high` -> `opus 5.5`.
 */
export function shortModelName(model: string | null | undefined): string | null {
  if (!model) return null;
  let id = model.slice(model.lastIndexOf('/') + 1);
  id = id.replace(/[-:#](low|medium|high|xhigh|max)$/i, '');
  id = id.replace(/[-@]\d{8}$/, '').replace(/-latest$/i, '');
  id = id.replace(/^(claude|anthropic)[-_ ]/i, '');
  id = id.replace(/(\d)-(\d)(?!\d)/g, '$1.$2');
  id = id.replace(/[-_]+/g, ' ').replace(/\s+/g, ' ').trim();
  return id || null;
}

/** Compact age: `now`, `5m`, `3h`, `2d`, `4w`, `7mo`, `2y`. */
export function formatCreatedAge(iso: string | null | undefined, nowMs: number = Date.now()): string {
  if (!iso) return '';
  const parsed = Date.parse(iso);
  if (Number.isNaN(parsed)) return '';
  const sec = Math.max(0, Math.floor((nowMs - parsed) / 1000));
  if (sec < 60) return 'now';
  const min = Math.floor(sec / 60);
  if (min < 60) return `${min}m`;
  const hours = Math.floor(min / 60);
  if (hours < 24) return `${hours}h`;
  const days = Math.floor(hours / 24);
  if (days < 14) return `${days}d`;
  if (days < 60) return `${Math.floor(days / 7)}w`;
  if (days < 730) return `${Math.floor(days / 30)}mo`;
  return `${Math.floor(days / 365)}y`;
}

/** `47 minutes ago`, `3 days ago`, `just now` (for titles and aria labels). */
export function createdAgeWords(iso: string | null | undefined, nowMs: number = Date.now()): string {
  const short = formatCreatedAge(iso, nowMs);
  if (!short) return '';
  if (short === 'now') return 'just now';
  const n = Number.parseInt(short, 10);
  const unit = short.replace(String(n), '');
  const names: Record<string, string> = { m: 'minute', h: 'hour', d: 'day', w: 'week', mo: 'month', y: 'year' };
  const name = names[unit] ?? unit;
  return `${n} ${name}${n === 1 ? '' : 's'} ago`;
}

/** Two-unit span such as `3d 4h`, `2h 15m`, `5m`, `40s`. */
export function formatSpan(ms: number): string {
  const total = Math.max(0, Math.floor(ms / 1000));
  if (total < 60) return `${total}s`;
  const min = Math.floor(total / 60);
  if (min < 60) return `${min}m`;
  const hours = Math.floor(min / 60);
  if (hours < 24) return min % 60 ? `${hours}h ${min % 60}m` : `${hours}h`;
  const days = Math.floor(hours / 24);
  return hours % 24 ? `${days}d ${hours % 24}h` : `${days}d`;
}

function absolute(iso: string | null | undefined): string | null {
  if (!iso) return null;
  const parsed = Date.parse(iso);
  if (Number.isNaN(parsed)) return null;
  return new Date(parsed).toLocaleString(undefined, {
    year: 'numeric',
    month: 'short',
    day: 'numeric',
    hour: '2-digit',
    minute: '2-digit',
  });
}

export interface DetailRow {
  label: string;
  value: string;
  /** Secondary text (relative time). */
  hint?: string;
}

export interface SessionDetail {
  title: string;
  status: SessionRecord['status'];
  statusLabel: string;
  model: string | null;
  gauge: ContextGauge;
  rows: DetailRow[];
}

export interface SessionDetailInput {
  contextWindow?: number | null;
  nowMs?: number;
  /** Title of the parent session, when known. */
  parentTitle?: string | null;
  /** Name of the automation that created the session, when known. */
  automationName?: string | null;
}

const STATUS_LABELS: Record<SessionRecord['status'], string> = {
  running: 'Running',
  idle: 'Idle',
  faulted: 'Failed',
  completed: 'Completed',
};

function formatTtl(seconds: number): string {
  return formatSpan(seconds * 1000);
}

/** Everything the hover panel shows, as plain data. */
export function buildSessionDetail(session: SessionRecord, input: SessionDetailInput = {}): SessionDetail {
  const nowMs = input.nowMs ?? Date.now();
  const gauge = contextGauge(session.context_tokens, resolveContextWindow(session.context_window, input.contextWindow));
  const createdMs = Date.parse(session.created_at);
  const lastIso = session.last_message_at ?? null;
  const lastMs = lastIso ? Date.parse(lastIso) : Number.NaN;
  const rows: DetailRow[] = [];

  const created = absolute(session.created_at);
  if (created) rows.push({ label: 'Created', value: created, hint: relativeTime(session.created_at, nowMs) });
  const last = absolute(lastIso);
  rows.push(
    last
      ? { label: 'Last message', value: last, hint: relativeTime(lastIso, nowMs) }
      : { label: 'Last message', value: 'None yet' },
  );
  if (!Number.isNaN(createdMs)) {
    const end = session.status === 'running' || Number.isNaN(lastMs) ? nowMs : lastMs;
    rows.push({
      label: 'Lifetime',
      value: formatSpan(end - createdMs),
      hint: session.status === 'running' ? 'and counting' : undefined,
    });
  }
  if (typeof session.message_count === 'number') {
    rows.push({ label: 'Messages', value: session.message_count.toLocaleString('en-US') });
  }
  if (session.working_dir) rows.push({ label: 'Directory', value: session.working_dir });
  if (typeof session.ttl_seconds === 'number' && session.ttl_seconds > 0) {
    rows.push({ label: 'Auto-delete', value: `after ${formatTtl(session.ttl_seconds)} idle` });
  }
  if (session.parent_session_id) {
    rows.push({ label: 'Parent', value: input.parentTitle?.trim() || session.parent_session_id.slice(0, 8) });
  }
  if (session.automation_id) {
    rows.push({ label: 'Automation', value: input.automationName?.trim() || session.automation_id.slice(0, 8) });
  }

  return {
    title: session.title?.trim() || 'Untitled session',
    status: session.status,
    statusLabel: STATUS_LABELS[session.status] ?? session.status,
    model: session.selected_model ?? null,
    gauge,
    rows,
  };
}
