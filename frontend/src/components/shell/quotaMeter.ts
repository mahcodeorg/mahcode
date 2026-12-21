// Status-bar quota meters (§5.6): one tiny bar per provider whose quota
// endpoint answers. The meter shows the most used bucket of the provider.

import type { AntigravityQuotaSnapshot } from '../../api/types';
import { quotaRows, type QuotaProvider } from '../../session/quotaModel';

export const QUOTA_WARN_AT = 0.8;
export const QUOTA_DANGER_AT = 0.95;

export type QuotaMeterTone = 'ok' | 'warn' | 'danger';

export interface QuotaMeter {
  provider: QuotaProvider;
  label: string;
  /** Used fraction 0..1. */
  fraction: number;
  /** "82%" */
  percent: string;
  tone: QuotaMeterTone;
  /** Multi-line tooltip: bucket, usage and reset time. */
  tooltip: string;
}

export const QUOTA_PROVIDERS: readonly QuotaProvider[] = ['antigravity', 'claude', 'codex', 'opencode'];

export const QUOTA_LABELS: Record<QuotaProvider, string> = {
  antigravity: 'Antigravity',
  claude: 'Claude',
  codex: 'Codex',
  opencode: 'OpenCode Go',
};

export function quotaTone(fraction: number): QuotaMeterTone {
  if (fraction >= QUOTA_DANGER_AT) return 'danger';
  if (fraction >= QUOTA_WARN_AT) return 'warn';
  return 'ok';
}

export function formatQuotaPercent(fraction: number): string {
  return `${Math.round(Math.min(1, Math.max(0, fraction)) * 100)}%`;
}

/** Meter for a snapshot, or `null` when the provider is unavailable / has no buckets. */
export function quotaMeter(provider: QuotaProvider, snapshot: AntigravityQuotaSnapshot | null | undefined, nowMs = Date.now()): QuotaMeter | null {
  if (!snapshot?.available) return null;
  const rows = quotaRows(snapshot, nowMs);
  if (rows.length === 0) return null;
  const worst = rows.reduce((a, b) => (b.fraction > a.fraction ? b : a));
  const label = QUOTA_LABELS[provider];
  const percent = formatQuotaPercent(worst.fraction);
  const lines = [`${label}: ${worst.label} ${percent} used`];
  lines.push(worst.resetIn ? `Resets in ${worst.resetIn}` : 'Reset time unknown');
  return { provider, label, fraction: worst.fraction, percent, tone: quotaTone(worst.fraction), tooltip: lines.join('\n') };
}
