import { useCallback, useEffect, useMemo } from 'react';
import { createTerminal, deleteTerminal } from '../../api/terminals';
import { transportFor } from '../../api/transportFor';
import { TerminalTabView } from '../terminal/TerminalTabView';
import { toast } from '../ui/Toast';
import type { LayoutTab } from '../../api/uiState';
import { sessionUiState } from '../../workspace/status';
import type { WorkspaceLayoutApi } from '../../workspace/useWorkspaceLayout';
import { topCornerGroups } from '../../layout/model';
import { SplitView } from '../tabs/SplitView';
import { TabGroupView } from '../tabs/TabGroupView';
import { newTabOptions, type NewTabOption } from '../tabs/newTabOptions';
import { SessionPane } from '../session/SessionPane';
import { renderDraftPane, type WorkspaceMainProps } from './WorkspaceMain';

export interface WorkspaceTabsProps {
  main: WorkspaceMainProps;
  shell: WorkspaceLayoutApi;
  desktop: boolean;
}

/** Keeps the session streaming while its pane is mounted (all visible panes stay live). */
function WatchedSessionPane({
  main: p,
  sessionId,
  desktopTabs,
  onOpenTerminalTab,
}: {
  main: WorkspaceMainProps;
  sessionId: string;
  desktopTabs: boolean;
  onOpenTerminalTab?: () => void;
}) {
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
      desktopTabs={desktopTabs}
      onOpenTerminalTab={onOpenTerminalTab}
      bot={p.botBySessionId?.(sessionId) ?? null}
      botActions={p.botActions}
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
  const transport = useMemo(() => transportFor(p.server), [p.server]);
  const workspace = p.layoutWorkspace ?? null;
  // "+ → Terminal" and the Overview's Terminal row: a fresh shell in the workspace folder, as its own tab.
  const openTerminalTab = useCallback(
    (groupId?: string) => {
      if (!workspace) return;
      createTerminal(p.api, workspace.projectId, { cwd: workspace.path })
        .then((record) => shell.openTerminal(record.id, { title: 'Terminal', groupId }))
        .catch((err: Error) => toast(err.message || 'Could not open a terminal', 'error'));
    },
    [p.api, shell, workspace],
  );
  const closeTab = (tabId: string) => {
    const tab = layout.tabs[tabId];
    if (tab?.kind === 'terminal') void deleteTerminal(p.api, tab.ref).catch(() => undefined);
    shell.closeTab(tabId);
  };
  const renderTab = (tab: LayoutTab) =>
    tab.kind === 'session' ? (
      <WatchedSessionPane
        key={tab.ref}
        main={p}
        sessionId={tab.ref}
        desktopTabs={desktop}
        onOpenTerminalTab={desktop && workspace ? () => openTerminalTab() : undefined}
      />
    ) : tab.kind === 'terminal' ? (
      <TerminalTabView key={tab.ref} terminalId={tab.ref} transport={transport} onClose={() => closeTab(tab.id)} />
    ) : (
      <div className="flex flex-1 items-center justify-center text-sm text-muted">Unsupported tab</div>
    );
  const corners = desktop ? topCornerGroups(layout.root) : null;
  const draftGroupId = desktop && p.draft ? layout.active_group_id : null;
  const pickNewTab = (groupId: string, option: NewTabOption) => {
    if (option.kind === 'terminal') {
      openTerminalTab(groupId);
      return;
    }
    shell.focusGroup(groupId);
    p.onNewDraft(option.model);
  };
  const renderGroup = (groupId: string) => {
    const group = layout.groups[groupId];
    if (!group) return null;
    const hasDraft = draftGroupId === groupId;
    const isPrimaryStrip = !desktop || corners?.left === groupId;
    const pinnedShell = p.pinnedTabsShell;
    return (
      <TabGroupView
        group={group}
        tabs={layout.tabs}
        sessionStates={sessionStates}
        tabTitles={tabTitles}
        tabSubtitles={pinnedShell?.tabSubtitles}
        tabTooltips={pinnedShell?.tabTooltips}
        active={multiple && layout.active_group_id === groupId}
        onFocus={shell.focusGroup}
        onActivateTab={(gid, tid) => {
          if (p.draft) p.onDiscardDraft?.();
          shell.activateTab(gid, tid);
        }}
        onCloseTab={closeTab}
        onNewTab={() => p.onNewDraft()}
        onReorderTab={desktop ? shell.reorderTab : undefined}
        onSplitTab={desktop ? shell.splitTab : undefined}
        renderTab={renderTab}
        leading={corners?.left === groupId ? p.tabChrome?.leading : undefined}
        trailing={corners?.right === groupId ? p.tabChrome?.trailing : undefined}
        newTabOptions={desktop ? newTabOptions(p.models, Boolean(workspace)) : undefined}
        onNewTabOption={desktop ? pickNewTab : undefined}
        draftTab={hasDraft ? { label: p.draftLabel ? `New · ${p.draftLabel}` : 'New session', onClose: () => p.onDiscardDraft?.() } : null}
        draftBody={hasDraft ? renderDraftPane(p, true) : undefined}
        compact={!desktop}
        previewSlot={Boolean(pinnedShell)}
        pinnedTabs={isPrimaryStrip ? pinnedShell?.items : undefined}
        activeSessionId={p.activeId}
        activeViewKind={pinnedShell?.activeViewKind ?? null}
        onActivatePinnedTab={isPrimaryStrip ? pinnedShell?.onActivate : undefined}
        onUnpinTab={isPrimaryStrip ? pinnedShell?.onUnpin : undefined}
        onPinSession={pinnedShell?.onPinSession}
        onReorderPinnedTab={isPrimaryStrip ? pinnedShell?.onReorder : undefined}
      />
    );
  };
  if (!desktop) return <div className="flex min-h-0 flex-1">{renderGroup(layout.active_group_id)}</div>;
  return <SplitView node={layout.root} renderGroup={renderGroup} onChangeRatio={shell.setRatio} />;
}
