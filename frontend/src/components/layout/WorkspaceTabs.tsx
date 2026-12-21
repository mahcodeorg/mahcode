import { useEffect, useMemo } from 'react';
import type { LayoutTab } from '../../api/uiState';
import { sessionUiState } from '../../workspace/status';
import type { WorkspaceLayoutApi } from '../../workspace/useWorkspaceLayout';
import { topCornerGroups } from '../../layout/model';
import { SplitView } from '../tabs/SplitView';
import { TabGroupView } from '../tabs/TabGroupView';
import { SessionPane } from '../session/SessionPane';
import type { WorkspaceMainProps } from './WorkspaceMain';

export interface WorkspaceTabsProps {
  main: WorkspaceMainProps;
  shell: WorkspaceLayoutApi;
  desktop: boolean;
}

/** Keeps the session streaming while its pane is mounted (all visible panes stay live). */
function WatchedSessionPane({ main: p, sessionId }: { main: WorkspaceMainProps; sessionId: string }) {
  const { socket } = p;
  useEffect(() => socket.watch(sessionId), [socket, sessionId]);
  const record = p.sessions.find((s) => s.id === sessionId) ?? null;
  const owner = record?.owner_session_id ? p.sessions.find((s) => s.id === record.owner_session_id) : null;
  return (
    <SessionPane
      key={sessionId}
      api={p.api}
      socket={socket}
      server={p.server}
      sessionId={sessionId}
      record={record}
      models={p.models}
      connection={p.connection}
      auth={p.auth}
      onEditServer={p.onEditServer}
      onOpenMenu={p.onOpenMenu}
      onSessionChanged={p.onSessionChanged}
      onSelectSession={p.select}
      projectPath={p.projects.find((x) => x.id === record?.project_id)?.path ?? null}
      commands={p.commands}
      automation={
        record?.automation_id
          ? {
              name: p.automations.names.get(record.automation_id) ?? 'an automation',
              onOpen: () => p.openAutomations({ kind: 'detail', id: record.automation_id! }),
            }
          : null
      }
      attachedSessions={p.sessions}
      ownerSession={
        owner ? { title: owner.title?.trim() || owner.agent || 'owner session', onOpen: () => p.select(owner.id) } : null
      }
      onDeleted={p.onSessionDeleted}
    />
  );
}

/** Tab groups in a binary split tree; one group's active tab on mobile (no splits). */
export function WorkspaceTabs({ main: p, shell, desktop }: WorkspaceTabsProps) {
  const { layout } = shell;
  const tabTitles = useMemo(
    () => new Map(p.sessions.map((s) => [s.id, s.title?.trim() || s.agent || 'Untitled session'] as const)),
    [p.sessions],
  );
  const sessionStates = useMemo(
    () => new Map(p.sessions.map((s) => [s.id, sessionUiState({ status: s.status, attention: s.attention, unread: s.unread })] as const)),
    [p.sessions],
  );
  const multiple = Object.keys(layout.groups).length > 1;
  const renderTab = (tab: LayoutTab) =>
    tab.kind === 'session' ? (
      <WatchedSessionPane key={tab.ref} main={p} sessionId={tab.ref} />
    ) : (
      <div className="flex flex-1 items-center justify-center text-sm text-muted">Unsupported tab</div>
    );
  const corners = desktop ? topCornerGroups(layout.root) : null;
  const renderGroup = (groupId: string) => {
    const group = layout.groups[groupId];
    if (!group) return null;
    return (
      <TabGroupView
        group={group}
        tabs={layout.tabs}
        sessionStates={sessionStates}
        tabTitles={tabTitles}
        active={multiple && layout.active_group_id === groupId}
        onFocus={shell.focusGroup}
        onActivateTab={shell.activateTab}
        onCloseTab={shell.closeTab}
        onNewTab={() => p.onNewDraft()}
        onReorderTab={desktop ? shell.reorderTab : undefined}
        onSplitTab={desktop ? shell.splitTab : undefined}
        renderTab={renderTab}
        leading={corners?.left === groupId ? p.tabChrome?.leading : undefined}
        trailing={corners?.right === groupId ? p.tabChrome?.trailing : undefined}
      />
    );
  };
  if (!desktop) return <div className="flex min-h-0 flex-1">{renderGroup(layout.active_group_id)}</div>;
  return <SplitView node={layout.root} renderGroup={renderGroup} onChangeRatio={shell.setRatio} />;
}
