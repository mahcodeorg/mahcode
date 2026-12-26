// Pure parser and time-formatting helpers for structured `[[mahcode:quota-limit]]`
// transcript cards emitted by `crates/mahcode-server/src/quota_block.rs`.

import type { QuotaBlockInfo } from '../api/types';

export const QUOTA_LIMIT_MARKER = '[[mahcode:quota-limit]]';

/**
 * Parse an assistant message body starting with `[[mahcode:quota-limit]]\n{...}`
 * into a `QuotaBlockInfo`. Returns `null` for normal messages or malformed JSON.
 */
export function parseQuotaLimitCard(content: string): QuotaBlockInfo | null {
  if (!content.startsWith(QUOTA_LIMIT_MARKER)) return null;
  const afterMarker = content.slice(QUOTA_LIMIT_MARKER.length);
  if (!afterMarker.startsWith('\n') && !afterMarker.startsWith('\r\n')) return null;
  const jsonText = afterMarker.trim();
  if (!jsonText.startsWith('{')) return null;

  try {
    const parsed = JSON.parse(jsonText) as Record<string, unknown>;
    if (!parsed || typeof parsed !== 'object' || Array.isArray(parsed)) return null;
    if (typeof parsed.provider !== 'string' || !parsed.provider.trim()) return null;
    if (typeof parsed.provider_label !== 'string' || !parsed.provider_label.trim()) return null;

    return {
      provider: parsed.provider,
      provider_label: parsed.provider_label,
      group_label: typeof parsed.group_label === 'string' ? parsed.group_label : null,
      window_label: typeof parsed.window_label === 'string' ? parsed.window_label : null,
      resets_at: typeof parsed.resets_at === 'string' ? parsed.resets_at : null,
      resume_at: typeof parsed.resume_at === 'string' ? parsed.resume_at : null,
      raw_message: typeof parsed.raw_message === 'string' ? parsed.raw_message : '',
      hit_at: typeof parsed.hit_at === 'string' ? parsed.hit_at : '',
      auto_resume_scheduled: Boolean(parsed.auto_resume_scheduled),
      auto_resume_at: typeof parsed.auto_resume_at === 'string' ? parsed.auto_resume_at : null,
    };
  } catch {
    return null;
  }
}

function isSameLocalDay(a: Date, b: Date): boolean {
  return (
    a.getFullYear() === b.getFullYear() &&
    a.getMonth() === b.getMonth() &&
    a.getDate() === b.getDate()
  );
}

/**
 * Format an ISO/RFC3339 timestamp into a compact local time string:
 * - Same day: `5:20 PM`
 * - Next day: `Tomorrow, 5:20 PM`
 * - Other day: `Dec 28, 5:20 PM`
 */
export function formatQuotaLocalTime(
  iso: string | null | undefined,
  nowMs: number = Date.now(),
): string | null {
  if (!iso) return null;
  const target = new Date(iso);
  if (Number.isNaN(target.getTime())) return null;

  const timeText = target.toLocaleTimeString(undefined, {
    hour: 'numeric',
    minute: '2-digit',
  });

  const now = new Date(nowMs);
  if (isSameLocalDay(target, now)) {
    return timeText;
  }

  const tomorrow = new Date(now.getFullYear(), now.getMonth(), now.getDate() + 1);
  if (isSameLocalDay(target, tomorrow)) {
    return `Tomorrow, ${timeText}`;
  }

  const dateText = target.toLocaleDateString(undefined, {
    month: 'short',
    day: 'numeric',
  });
  return `${dateText}, ${timeText}`;
}

/**
 * Format a relative countdown from `nowMs` until `iso`:
 * e.g. `in 1h 12m`, `in 45m`, `in <1m`, or `now`.
 */
export function formatQuotaCountdown(
  iso: string | null | undefined,
  nowMs: number = Date.now(),
): string | null {
  if (!iso) return null;
  const targetMs = Date.parse(iso);
  if (Number.isNaN(targetMs)) return null;

  const diffMs = targetMs - nowMs;
  if (diffMs <= 0) return 'now';

  const totalMinutes = Math.floor(diffMs / 60_000);
  if (totalMinutes < 1) return 'in <1m';

  const days = Math.floor(totalMinutes / (60 * 24));
  const hours = Math.floor((totalMinutes % (60 * 24)) / 60);
  const minutes = totalMinutes % 60;

  if (days > 0) {
    return hours > 0 ? `in ${days}d ${hours}h` : `in ${days}d`;
  }
  if (hours > 0) {
    return minutes > 0 ? `in ${hours}h ${minutes}m` : `in ${hours}h`;
  }
  return `in ${minutes}m`;
}

/**
 * Build the short amber sidebar status label for a quota-blocked bot:
 * e.g. `Quota · 5:20 PM` or `Quota limit`.
 */
export function formatQuotaBotStatus(
  info: Pick<QuotaBlockInfo, 'resets_at' | 'resume_at'>,
  nowMs: number = Date.now(),
): string {
  const time = formatQuotaLocalTime(info.resets_at ?? info.resume_at, nowMs);
  return time ? `Quota · ${time}` : 'Quota limit';
}

/**
 * Build the header pill text for `QuotaLimitCard`:
 * e.g. `Quota limit · Claude 5h` or `Antigravity · Gemini 5h`.
 */
export function formatQuotaBadgeLabel(info: QuotaBlockInfo): string {
  const windowSuffix = info.window_label?.trim() ? ` ${info.window_label.trim()}` : '';
  const group = info.group_label?.trim();
  if (group && group.toLowerCase() !== info.provider_label.toLowerCase()) {
    return `${info.provider_label} · ${group}${windowSuffix}`;
  }
  return `Quota limit · ${info.provider_label}${windowSuffix}`;
}
