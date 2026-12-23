import { useRef, useState } from 'react';
import type { RelayStatus } from '../../api/http';
import type { SessionRecord } from '../../api/types';
import type {
  UsageHistory,
  UsageHistoryQuery,
  UsageMode,
  UsageOverview,
  UsagePrefs,
  UsageProviderId,
} from '../../api/usage';
import type { WorkspaceRecord } from '../../api/workspaces';
import type { ConnectionState } from '../../api/ws';
import { Menu, MenuItem, MenuLabel } from '../ui/Menu';
import type { QuotaMeter } from '../shell/quotaMeter';
import { StatusBar, type StatusBarItem } from '../shell/StatusBar';
import { ProcessCount, QuotaMeterChip, RelayChip } from '../shell/StatusBarParts';
import { STATUS_BAR_ITEMS, isItemVisible, toggleItem } from '../shell/statusBarItems';
import { UsageStrip } from '../usage/UsageStrip';
import { StatusDot } from './sidebar/ServerTabs';

export function sessionCounts(sessions: readonly SessionRecord[]): { working: number; needsYou: number } {
  let working = 0;
  let needsYou = 0;
  for (const s of sessions) {
    if (s.parent_session_id) continue;
    if (s.attention) needsYou += 1;
    else if (s.status === 'running') working += 1;
  }
  return { working, needsYou };
}

export interface StatusBarUsage {
  overview: UsageOverview | null;
  prefs: UsagePrefs;
  refreshing: Set<UsageProviderId>;
  onRefresh: (id: UsageProviderId) => void;
  onRefreshAll: () => void;
  onModeChange: (mode: UsageMode) => void;
  onOpenSettings: () => void;
  getHistory?: (query: UsageHistoryQuery) => Promise<UsageHistory>;
}

/** Live data for the optional status-bar items (multi-host, quotas, processes, relay). */
export interface StatusBarExtras {
  hostCount: { reachable: number; total: number } | null;
  quotas: readonly QuotaMeter[];
  usage?: StatusBarUsage;
  processCount: number;
  relay: RelayStatus | null;
  /** Hidden item ids (synced in the active host's UI prefs). */
  hidden: readonly string[];
  onChangeHidden: (hidden: string[]) => void;
}

export function ShellStatusBar({
  connection,
  serverName,
  version,
  sessions,
  workspace,
  extras,
}: {
  connection: ConnectionState;
  serverName: string;
  version: string;
  sessions: readonly SessionRecord[];
  workspace: WorkspaceRecord | null;
  extras?: StatusBarExtras;
}) {
  const barRef = useRef<HTMLElement>(null);
  const [menuOpen, setMenuOpen] = useState(false);
  const shown = (id: string) => isItemVisible(extras?.hidden, id);
  const { working, needsYou } = sessionCounts(sessions);
  const items: StatusBarItem[] = [];
  if (shown('sessions')) {
    if (working > 0) items.push({ id: 'working', label: 'working', value: String(working), tone: 'ok' });
    if (needsYou > 0) items.push({ id: 'needs-you', label: 'needs you', value: String(needsYou), tone: 'warn' });
  }
  const git = workspace?.git;
  const label = connection === 'open' ? 'connected' : connection === 'connecting' ? 'connecting' : 'offline';
  const hostCount = extras?.hostCount;
  const showQuota = shown('quota');
  const usageOverview = extras?.usage?.overview ?? null;
  const showUsageStrip = showQuota && usageOverview !== null && extras?.usage !== undefined;
  const quotas = showQuota && !showUsageStrip ? (extras?.quotas ?? []) : [];
  const showProcesses = shown('processes') && (extras?.processCount ?? 0) > 0;
  const showRelay = shown('relay') && extras?.relay;
  return (
    <>
      <StatusBar
        ref={barRef}
        onContextMenu={
          extras
            ? (event) => {
                event.preventDefault();
                setMenuOpen(true);
              }
            : undefined
        }
        left={
          shown('host') ? (
            <span className="inline-flex items-center gap-1.5" title={`${serverName}: ${label}`}>
              <StatusDot status={connection === 'open' ? 'connected' : connection === 'connecting' ? 'connecting' : 'error'} />
              <span className="truncate">{serverName}</span>
              {hostCount && hostCount.total >= 2 ? (
                <span
                  className="font-mono tabular-nums text-faint"
                  title={`${hostCount.reachable} of ${hostCount.total} hosts reachable`}
                >
                  {hostCount.reachable}/{hostCount.total}
                </span>
              ) : null}
            </span>
          ) : null
        }
        items={items}
        middle={
          <>
            {showUsageStrip && extras?.usage && usageOverview ? (
              <UsageStrip
                overview={usageOverview}
                prefs={extras.usage.prefs}
                refreshing={extras.usage.refreshing}
                onRefresh={extras.usage.onRefresh}
                onRefreshAll={extras.usage.onRefreshAll}
                onModeChange={extras.usage.onModeChange}
                onOpenSettings={extras.usage.onOpenSettings}
                getHistory={extras.usage.getHistory}
              />
            ) : (
              quotas.map((meter) => <QuotaMeterChip key={meter.provider} meter={meter} />)
            )}
            {showProcesses ? <ProcessCount count={extras?.processCount ?? 0} /> : null}
            {showRelay && extras?.relay ? <RelayChip status={extras.relay} /> : null}
          </>
        }
        right={
          <>
            {shown('branch') && git?.branch ? (
              <span className="font-mono">
                {git.branch}
                {git.ahead > 0 ? ` ↑${git.ahead}` : ''}
                {git.behind > 0 ? ` ↓${git.behind}` : ''}
                {git.dirty_files > 0 ? ` ●${git.dirty_files}` : ''}
              </span>
            ) : null}
            {shown('version') && version ? <span className="font-mono">v{version}</span> : null}
          </>
        }
      />
      {menuOpen && extras ? (
        <Menu anchorRef={barRef} onClose={() => setMenuOpen(false)} label="Status bar items" align="end" width={224}>
          <MenuLabel>Status bar items</MenuLabel>
          {STATUS_BAR_ITEMS.map((item) => (
            <MenuItem
              key={item.id}
              checked={isItemVisible(extras.hidden, item.id)}
              onSelect={() => extras.onChangeHidden(toggleItem(extras.hidden, item.id))}
            >
              {item.label}
            </MenuItem>
          ))}
        </Menu>
      ) : null}
    </>
  );
}
