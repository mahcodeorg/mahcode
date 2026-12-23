import type {
  ProviderUsage,
  UsageMode,
  UsageOverview,
  UsagePrefs,
  UsageProviderId,
  UsageStatus,
  UsageWindow,
} from '../../api/usage';
import { formatCacheAge, formatResetIn } from '../../session/quotaModel';
import { formatQuotaPercent, quotaTone, type QuotaMeterTone } from '../shell/quotaMeter';

export interface UsageGroupSummaryItem {
  label: string;
  usedFraction: number;
  displayFraction: number;
  percent: string;
  tone: QuotaMeterTone;
}

/**
 * Order and filter providers according to `prefs.order` and `prefs.hidden`.
 * Providers with status `not_configured` are hidden by default unless every
 * visible (non-hidden) provider is `not_configured`.
 */
export function orderedProviders(overview: UsageOverview, prefs: UsagePrefs): ProviderUsage[] {
  const hidden = new Set<UsageProviderId>(prefs.hidden);
  const rank = new Map<UsageProviderId, number>(prefs.order.map((id, idx) => [id, idx]));

  const visible = overview.providers
    .filter((p) => !hidden.has(p.id))
    .slice()
    .sort((a, b) => {
      const ra = rank.get(a.id) ?? Number.MAX_SAFE_INTEGER;
      const rb = rank.get(b.id) ?? Number.MAX_SAFE_INTEGER;
      return ra - rb;
    });

  const configured = visible.filter((p) => p.status !== 'not_configured');
  return configured.length > 0 ? configured : visible;
}

/** Resolve the provider's `headline` reference to its `UsageWindow`, or `null`. */
export function headlineWindow(provider: ProviderUsage): UsageWindow | null {
  if (!provider.headline) return null;
  const group = provider.groups.find((g) => g.label === provider.headline?.group);
  if (!group) return null;
  return group.windows.find((w) => w.id === provider.headline?.window_id) ?? null;
}

function clampUsed(used: number): number {
  return Number.isFinite(used) ? Math.min(1, Math.max(0, used)) : 0;
}

/** Convert a `used` fraction (`0..1`) to the displayed fraction for `mode`. */
export function displayFraction(used: number, mode: UsageMode): number {
  const clamped = clampUsed(used);
  return mode === 'left' ? 1 - clamped : clamped;
}

/** Format a `0..1` fraction as a rounded percentage string (e.g. `"97%"`). */
export function formatPercent(fraction: number): string {
  return formatQuotaPercent(fraction);
}

/** Map a *used* fraction (`0..1`) to its severity tone (`ok` / `warn` / `danger`). */
export function rowTone(used: number): QuotaMeterTone {
  return quotaTone(used);
}

/** Format an ISO reset timestamp into a compact relative duration (e.g. `"3d 20h"`). */
export function resetIn(resetsAt: string | null | undefined, nowMs = Date.now()): string | null {
  return formatResetIn(resetsAt, nowMs);
}

/** Format a snapshot's `fetched_at` timestamp for the detail card header (e.g. `"Updated just now"`). */
export function updatedLabel(fetchedAt: string | null | undefined, nowMs = Date.now()): string | null {
  const age = formatCacheAge(fetchedAt, nowMs);
  if (!age) return null;
  return age === '<1m ago' ? 'Updated just now' : `Updated ${age}`;
}

/** Human-readable state label for a provider status. */
export function statusText(status: UsageStatus): string {
  switch (status) {
    case 'ok':
      return 'OK';
    case 'stale':
      return 'Stale';
    case 'refresh_failed':
      return 'Refresh failed';
    case 'sign_in_required':
      return 'Sign-in expired';
    case 'not_configured':
      return 'Not configured';
  }
}

/**
 * Shorten verbose group labels for compact inline row summaries
 * (e.g. `"Claude and GPT models"` -> `"Claude/GPT"`, `"Gemini Models"` -> `"Gemini"`).
 */
export function shortGroupLabel(label: string): string {
  const trimmed = label.trim().replace(/\s+models$/i, '');
  if (trimmed.toLowerCase() === 'claude and gpt') return 'Claude/GPT';
  return trimmed;
}

/**
 * Summarize each group of a grouped provider using its most constrained window.
 * Returns an empty array when the provider has 1 or fewer groups, or when any
 * group is named `"All models"` (case-insensitive), so those providers use the
 * standard headline row layout.
 */
export function groupSummary(provider: ProviderUsage, mode: UsageMode): UsageGroupSummaryItem[] {
  if (provider.groups.length <= 1) return [];
  if (provider.groups.some((g) => g.label.trim().toLowerCase() === 'all models')) return [];

  const items: UsageGroupSummaryItem[] = [];
  for (const group of provider.groups) {
    if (group.windows.length === 0) continue;
    const worst = group.windows.reduce((a, b) =>
      clampUsed(b.used_fraction) > clampUsed(a.used_fraction) ? b : a,
    );
    const worstUsed = clampUsed(worst.used_fraction);
    const shown = displayFraction(worstUsed, mode);
    items.push({
      label: shortGroupLabel(group.label),
      usedFraction: worstUsed,
      displayFraction: shown,
      percent: formatPercent(shown),
      tone: rowTone(worstUsed),
    });
  }
  return items;
}

function needsAttention(status: UsageStatus): boolean {
  return status === 'refresh_failed' || status === 'sign_in_required';
}

/**
 * Pick the single visible provider that most needs attention for the collapsed
 * mobile strip: `refresh_failed` / `sign_in_required` providers win over
 * working ones; otherwise the provider with the highest headline `used_fraction`.
 */
export function worstProvider(
  overview: UsageOverview,
  prefs: UsagePrefs,
): ProviderUsage | null {
  const visible = orderedProviders(overview, prefs);
  if (visible.length === 0) return null;

  const attention = visible.find((p) => needsAttention(p.status));
  if (attention) return attention;

  let best = visible[0]!;
  const headlineUsed = (p: ProviderUsage): number => {
    const hw = headlineWindow(p);
    return hw ? clampUsed(hw.used_fraction) : -1;
  };
  let bestUsed = headlineUsed(best);

  for (let i = 1; i < visible.length; i += 1) {
    const candidate = visible[i]!;
    const used = headlineUsed(candidate);
    if (used > bestUsed) {
      best = candidate;
      bestUsed = used;
    }
  }

  return best;
}
