import { useCallback, useMemo } from 'react';
import type { ApiClient } from '../../api/http';
import type { SessionRecord } from '../../api/types';
import { DEFAULT_USAGE_PREFS, type UsageMode } from '../../api/usage';
import type { MahcodeSocket } from '../../api/ws';
import type { UiStateSync } from '../../workspace/useUiStateSync';
import { useProviderQuotas } from '../../workspace/useProviderQuotas';
import { useRelayStatus } from '../../workspace/useRelayStatus';
import { useRunningProcessCount } from '../../workspace/useRunningProcessCount';
import { useUsageOverview } from '../usage/useUsageOverview';
import type { StatusBarExtras, StatusBarUsage } from './ShellStatusBar';

/** Gathers the status bar's optional items for the active daemon. */
export function useStatusBarData(input: {
  api: ApiClient;
  socket: MahcodeSocket;
  sessions: readonly SessionRecord[];
  reachable: number;
  total: number;
  /** Hidden item ids live in the active host's synced UI prefs. */
  ui: UiStateSync;
  onOpenQuotaSettings?: () => void;
}): StatusBarExtras {
  const { api, socket, sessions, reachable, total, ui, onOpenQuotaSettings } = input;
  const hidden = ui.prefs.panels.status_bar_hidden;
  const update = ui.update;
  const onChangeHidden = useCallback((next: string[]) => update({ prefs: { panels: { status_bar_hidden: next } } }), [update]);
  const onModeChange = useCallback((mode: UsageMode) => update({ prefs: { usage: { mode } } }), [update]);
  const hostCount = useMemo(() => ({ reachable, total }), [reachable, total]);
  const usageState = useUsageOverview(api, socket);
  const quotas = useProviderQuotas(api, usageState.overview === null);
  const relay = useRelayStatus(api);
  const processCount = useRunningProcessCount(api, socket, sessions);

  const usagePrefs = ui.prefs.usage ?? DEFAULT_USAGE_PREFS;
  const getHistory = useCallback((q: Parameters<ApiClient['getUsageHistory']>[0]) => api.getUsageHistory(q), [api]);
  const usage = useMemo<StatusBarUsage>(
    () => ({
      overview: usageState.overview,
      prefs: usagePrefs,
      refreshing: usageState.refreshing,
      onRefresh: usageState.refresh,
      onRefreshAll: usageState.refreshAll,
      onModeChange,
      onOpenSettings: onOpenQuotaSettings ?? (() => {}),
      getHistory,
    }),
    [
      usageState.overview,
      usagePrefs,
      usageState.refreshing,
      usageState.refresh,
      usageState.refreshAll,
      onModeChange,
      onOpenQuotaSettings,
      getHistory,
    ],
  );

  return useMemo(
    () => ({ hostCount, quotas, usage, processCount, relay, hidden: hidden ?? [], onChangeHidden }),
    [hostCount, quotas, usage, processCount, relay, hidden, onChangeHidden],
  );
}
