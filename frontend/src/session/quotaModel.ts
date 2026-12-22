// Pure view-model helpers for the Antigravity quota meter.
//
// - `isAntigravityModel`: detects an Antigravity-selected model in ONE place
//   (model ids are prefixed `antigravity/` or `agy/` — see the daemon's
//   `dispatch_external.rs` / `is_external_agent`).
// - `bucketTone`: good < 0.6 (normal), warn 0.6–0.85 (amber), low ≥ 0.85 (red).
// - `bucketLabel`: short label from the window (`weekly` → Weekly, `5h` → 5-hour).
// - `quotaRows`: maps an `AntigravityQuotaSnapshot` to display rows.

import type { AntigravityBucket, AntigravityGroup } from '../api/types';

/** One bucket row rendered inside the Quota section. */
export interface QuotaRow {
  group: string;
  /** Short label derived from the window: `weekly` → Weekly, `5h` → 5-hour, else raw window. */
  label: string;
  /** Bucket displayName verbatim from the API (e.g. "Weekly Limit Remaining"). */
  displayName: string;
  /** Bucket description verbatim from the API (muted line below the name). */
  description: string | null;
  fraction: number; // 0..1 (used fraction)
  percent: string; // "6% used"
  tone: 'good' | 'warn' | 'low';
  /** Compact relative time until reset (e.g. "5d 17h", "1h 38m", "now"), or null if invalid. */
  resetIn: string | null;
  /** True when the bucket's reset timestamp is already in the past. */
  resetPassed: boolean;
  /** Optional multiplier badge (e.g. "2x"). */
  multiplier: string | null;
}

const MS_PER_MIN = 60_000;
const MINS_PER_HOUR = 60;
const MINS_PER_DAY = 24 * MINS_PER_HOUR;

/** True when `resetTime` parses to an instant at or before `nowMs`. */
export function isResetPassed(resetTime: string | null | undefined, nowMs = Date.now()): boolean {
  if (!resetTime) return false;
  const targetMs = Date.parse(resetTime);
  return Number.isFinite(targetMs) && targetMs <= nowMs;
}

/** Compact age of a cached snapshot (e.g. "<1m ago", "5m ago", "3h ago", "2d ago"). */
export function formatCacheAge(fetchedAt: string | null | undefined, nowMs = Date.now()): string | null {
  if (!fetchedAt) return null;
  const ts = Date.parse(fetchedAt);
  if (!Number.isFinite(ts)) return null;
  const diffMs = Math.max(0, nowMs - ts);
  if (diffMs < MS_PER_MIN) return '<1m ago';
  const totalMins = Math.floor(diffMs / MS_PER_MIN);
  if (totalMins >= MINS_PER_DAY) return `${Math.floor(totalMins / MINS_PER_DAY)}d ago`;
  if (totalMins >= MINS_PER_HOUR) return `${Math.floor(totalMins / MINS_PER_HOUR)}h ago`;
  return `${totalMins}m ago`;
}

/** Formats an ISO reset timestamp into a compact relative duration (e.g. "5d 17h", "1h 38m", "now"). */
export function formatResetIn(resetTime: string | null | undefined, nowMs = Date.now()): string | null {
  if (!resetTime) return null;
  const targetMs = Date.parse(resetTime);
  if (!Number.isFinite(targetMs)) return null;

  const diffMs = targetMs - nowMs;
  if (diffMs <= 0) return 'now';
  if (diffMs < MS_PER_MIN) return '<1m';

  const totalMins = Math.floor(diffMs / MS_PER_MIN);
  if (totalMins >= MINS_PER_DAY) {
    const days = Math.floor(totalMins / MINS_PER_DAY);
    const hours = Math.floor((totalMins % MINS_PER_DAY) / MINS_PER_HOUR);
    return hours > 0 ? `${days}d ${hours}h` : `${days}d`;
  }
  if (totalMins >= MINS_PER_HOUR) {
    const hours = Math.floor(totalMins / MINS_PER_HOUR);
    const mins = totalMins % MINS_PER_HOUR;
    return mins > 0 ? `${hours}h ${mins}m` : `${hours}h`;
  }
  return `${totalMins}m`;
}

/** True when `modelId` is an Antigravity model (provider/origin `antigravity` / `agy`). */
export function isAntigravityModel(modelId: string | undefined | null): boolean {
  if (!modelId) return false;
  const lower = modelId.toLowerCase();
  return lower.startsWith('antigravity/') || lower.startsWith('agy/') || lower === 'antigravity' || lower === 'agy';
}

/** True when `modelId` routes to the Claude Code engine (`claude-code/…` or `claude-cli/…`). */
export function isClaudeCodeModel(modelId: string | undefined | null): boolean {
  if (!modelId) return false;
  const lower = modelId.toLowerCase();
  return lower.startsWith('claude-code/') || lower.startsWith('claude-cli/') || lower === 'claude-code' || lower === 'claude-cli';
}

/** True when `modelId` routes to the Codex engine (`codex/…` or `codex-cli/…`). */
export function isCodexModel(modelId: string | undefined | null): boolean {
  if (!modelId) return false;
  const lower = modelId.toLowerCase();
  return lower.startsWith('codex/') || lower.startsWith('codex-cli/') || lower === 'codex' || lower === 'codex-cli';
}

/** True when `modelId` routes to OpenCode Go (`opencode-go/…` or `opencode-go`). */
export function isOpencodeGoModel(modelId: string | undefined | null): boolean {
  if (!modelId) return false;
  const lower = modelId.toLowerCase();
  return lower.startsWith('opencode-go/') || lower === 'opencode-go';
}

/** Which quota meter (if any) applies to the selected model. */
export type QuotaProvider = 'antigravity' | 'claude' | 'codex' | 'opencode';

export function quotaProvider(modelId: string | undefined | null): QuotaProvider | null {
  if (isAntigravityModel(modelId)) return 'antigravity';
  if (isClaudeCodeModel(modelId)) return 'claude';
  if (isCodexModel(modelId)) return 'codex';
  if (isOpencodeGoModel(modelId)) return 'opencode';
  return null;
}

/** Maps used fraction (0..1) to a severity tone: >= 85% -> low, >= 60% -> warn, else good. */
export function bucketTone(usedFraction: number): 'good' | 'warn' | 'low' {
  if (usedFraction >= 0.85) return 'low';
  if (usedFraction >= 0.6) return 'warn';
  return 'good';
}

/** Short bucket label derived from the window: `weekly` → Weekly, `5h` → 5-hour, else raw window. */
export function bucketLabel(windowValue: string): string {
  const key = windowValue.toLowerCase();
  if (key === 'weekly') return 'Weekly';
  if (key === '5h') return '5-hour';
  return windowValue;
}

/** Maps a snapshot to per-bucket display rows, skipping groups with no buckets. */
export function quotaRows(snapshot: { groups: AntigravityGroup[] }, nowMs = Date.now()): QuotaRow[] {
  const rows: QuotaRow[] = [];
  for (const group of snapshot.groups) {
    if (!group.buckets || group.buckets.length === 0) continue;
    for (const bucket of group.buckets) {
      const remaining = Math.min(1, Math.max(0, bucket.remainingFraction));
      const used = 1 - remaining;
      rows.push({
        group: group.displayName,
        label: bucketLabel(bucket.window),
        displayName: bucket.displayName,
        description: bucket.description ?? null,
        fraction: used,
        percent: `${Math.round(used * 100)}% used`,
        tone: bucketTone(used),
        resetIn: formatResetIn(bucket.resetTime, nowMs),
        resetPassed: isResetPassed(bucket.resetTime, nowMs),
        multiplier: bucket.multiplier ?? null,
      });
    }
  }
  return rows;
}

export { type AntigravityBucket, type AntigravityGroup };
