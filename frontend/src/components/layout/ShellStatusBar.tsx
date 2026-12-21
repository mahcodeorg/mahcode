import type { SessionRecord } from '../../api/types';
import type { WorkspaceRecord } from '../../api/workspaces';
import type { ConnectionState } from '../../api/ws';
import { StatusBar, type StatusBarItem } from '../shell/StatusBar';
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

export function ShellStatusBar({
  connection,
  serverName,
  version,
  sessions,
  workspace,
}: {
  connection: ConnectionState;
  serverName: string;
  version: string;
  sessions: readonly SessionRecord[];
  workspace: WorkspaceRecord | null;
}) {
  const { working, needsYou } = sessionCounts(sessions);
  const items: StatusBarItem[] = [];
  if (working > 0) items.push({ id: 'working', label: 'working', value: String(working), tone: 'ok' });
  if (needsYou > 0) items.push({ id: 'needs-you', label: 'needs you', value: String(needsYou), tone: 'warn' });
  const git = workspace?.git;
  const label = connection === 'open' ? 'connected' : connection === 'connecting' ? 'connecting' : 'offline';
  return (
    <StatusBar
      left={
        <span className="inline-flex items-center gap-1.5" title={`${serverName}: ${label}`}>
          <StatusDot status={connection === 'open' ? 'connected' : connection === 'connecting' ? 'connecting' : 'error'} />
          <span className="truncate">{serverName}</span>
        </span>
      }
      items={items}
      right={
        <>
          {git?.branch ? (
            <span className="font-mono">
              {git.branch}
              {git.ahead > 0 ? ` ↑${git.ahead}` : ''}
              {git.behind > 0 ? ` ↓${git.behind}` : ''}
              {git.dirty_files > 0 ? ` ●${git.dirty_files}` : ''}
            </span>
          ) : null}
          {version ? <span className="font-mono">v{version}</span> : null}
        </>
      }
    />
  );
}
