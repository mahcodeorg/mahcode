import { useCallback, useMemo } from 'react';
import type { ApiClient } from '../../api/http';
import type { SessionRecord } from '../../api/types';
import type { MahcodeSocket } from '../../api/ws';
import type { UiStateSync } from '../../workspace/useUiStateSync';
import { useProviderQuotas } from '../../workspace/useProviderQuotas';
import { useRelayStatus } from '../../workspace/useRelayStatus';
import { useRunningProcessCount } from '../../workspace/useRunningProcessCount';
import type { StatusBarExtras } from './ShellStatusBar';

/** Gathers the status bar's optional items for the active daemon. */
export function useStatusBarData(input: {
  api: ApiClient;
  socket: MahcodeSocket;
  sessions: readonly SessionRecord[];
  reachable: number;
  total: number;
  /** Hidden item ids live in the active host's synced UI prefs. */
  ui: UiStateSync;
}): StatusBarExtras {
  const { api, socket, sessions, reachable, total, ui } = input;
  const hidden = ui.prefs.panels.status_bar_hidden;
  const update = ui.update;
  const onChangeHidden = useCallback((next: string[]) => update({ prefs: { panels: { status_bar_hidden: next } } }), [update]);
  const hostCount = useMemo(() => ({ reachable, total }), [reachable, total]);
  const quotas = useProviderQuotas(api);
  const relay = useRelayStatus(api);
  const processCount = useRunningProcessCount(api, socket, sessions);
  return useMemo(
    () => ({ hostCount, quotas, processCount, relay, hidden: hidden ?? [], onChangeHidden }),
    [hostCount, quotas, processCount, relay, hidden, onChangeHidden],
  );
}
