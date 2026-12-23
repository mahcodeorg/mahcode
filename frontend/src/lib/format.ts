// Small presentation helpers shared across components.

export function relativeTime(iso: string | null | undefined, now = Date.now()): string {
  if (!iso) return '';
  const then = Date.parse(iso);
  if (Number.isNaN(then)) return '';
  const seconds = Math.max(0, Math.round((now - then) / 1000));
  if (seconds < 45) return 'just now';
  const minutes = Math.round(seconds / 60);
  if (minutes < 60) return `${minutes}m ago`;
  const hours = Math.round(minutes / 60);
  if (hours < 24) return `${hours}h ago`;
  const days = Math.round(hours / 24);
  if (days < 7) return `${days}d ago`;
  return new Date(then).toLocaleDateString(undefined, { month: 'short', day: 'numeric' });
}

export function formatDuration(ms: number): string {
  const total = Math.max(0, Math.floor(ms / 1000));
  if (total < 60) return `${total}s`;
  const m = Math.floor(total / 60);
  const s = total % 60;
  if (m < 60) return `${m}m ${s.toString().padStart(2, '0')}s`;
  const h = Math.floor(m / 60);
  return `${h}h ${(m % 60).toString().padStart(2, '0')}m`;
}

export function formatTokens(n: number): string {
  if (n < 1000) return `${n}`;
  if (n < 1_000_000) return `${(n / 1000).toFixed(n < 10_000 ? 1 : 0)}k`;
  return `${(n / 1_000_000).toFixed(1)}M`;
}

function truncate(text: string, max: number): string {
  const single = text.replace(/\s+/g, ' ').trim();
  return single.length > max ? `${single.slice(0, max - 1)}…` : single;
}

const SUMMARY_KEYS = [
  'command',
  'file_path',
  'path',
  'filePath',
  'pattern',
  'query',
  'url',
  'description',
  'prompt',
  'Prompt',
  'question',
  'agent',
  'name',
  'title',
  'action',
];

/** One-line argument summary for a tool card header (mirrors the TUI card label). */
export function summarizeToolArgs(args: unknown, max = 96): string {
  if (args === null || args === undefined) return '';
  if (typeof args === 'string') {
    try {
      return summarizeToolArgs(JSON.parse(args), max);
    } catch {
      return truncate(args, max);
    }
  }
  if (typeof args !== 'object') return truncate(String(args), max);
  const record = args as Record<string, unknown>;
  for (const key of SUMMARY_KEYS) {
    const value = record[key];
    if (typeof value === 'string' && value.trim()) return truncate(value, max);
  }
  const first = Object.values(record).find((v) => typeof v === 'string' && v.trim());
  if (typeof first === 'string') return truncate(first, max);
  return truncate(JSON.stringify(args), max);
}

export function prettyJson(value: unknown): string {
  if (typeof value === 'string') {
    try {
      return JSON.stringify(JSON.parse(value), null, 2);
    } catch {
      return value;
    }
  }
  try {
    return JSON.stringify(value, null, 2) ?? '';
  } catch {
    return String(value);
  }
}

/** "Retrying 3 of 10 in 5s", for a failed model request that is being repeated. */
export function retryText(retry: { attempt: number; max_retries: number; retry_in_seconds: number }): string {
  return `Retrying ${retry.attempt} of ${retry.max_retries} in ${retry.retry_in_seconds}s`;
}

/** A utility model call queued behind the daemon's limit on parallel calls. */
export const WAITING_FOR_SLOT = 'Waiting for a free slot';
