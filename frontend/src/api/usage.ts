// TypeScript contract for Usage panel (E9 Q0).
// Pure types, constants, and route path builders (no fetch code).

export type UsageProviderId = 'claude' | 'codex' | 'antigravity' | 'opencode-go';

export type UsageStatus =
  | 'ok'
  | 'stale'
  | 'refresh_failed'
  | 'sign_in_required'
  | 'not_configured';

export interface UsageWindow {
  id: string;
  label: string;
  used_fraction: number;
  resets_at: string | null;
  multiplier?: string | null;
}

export interface UsageGroup {
  label: string;
  windows: UsageWindow[];
}

export interface UsageHeadline {
  group: string;
  window_id: string;
}

export interface ProviderUsage {
  id: UsageProviderId;
  label: string;
  plan: string | null;
  status: UsageStatus;
  message: string | null;
  fetched_at: string | null;
  can_refresh: boolean;
  groups: UsageGroup[];
  headline: UsageHeadline | null;
}

export interface UsageOverview {
  providers: ProviderUsage[];
}

export interface UsageHistoryPoint {
  t: string;
  used_fraction: number;
}

export interface UsageHistory {
  points: UsageHistoryPoint[];
}

export interface UsageUpdatedEvent {
  type: 'usage_updated';
  provider: UsageProviderId;
}

export type UsageMode = 'used' | 'left';

export interface UsagePrefs {
  mode: UsageMode;
  hidden: UsageProviderId[];
  order: UsageProviderId[];
}

export const DEFAULT_USAGE_PREFS: UsagePrefs = {
  mode: 'used',
  hidden: [],
  order: ['claude', 'codex', 'antigravity', 'opencode-go'],
};

export interface UsageHistoryQuery {
  provider: UsageProviderId;
  window: string;
  since?: string;
  group?: string;
}

export const usageRoutes = {
  overview: (): string => '/api/usage',
  refreshAll: (): string => '/api/usage/refresh',
  refresh: (id: UsageProviderId): string =>
    `/api/usage/${encodeURIComponent(id)}/refresh`,
  history: (query: UsageHistoryQuery): string => {
    const params = new URLSearchParams();
    params.set('provider', query.provider);
    params.set('window', query.window);
    if (query.since !== undefined) params.set('since', query.since);
    if (query.group !== undefined) params.set('group', query.group);
    return `/api/usage/history?${params.toString()}`;
  },
} as const;
