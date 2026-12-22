import type { ReactNode } from 'react';
import type { BotView } from '../../api/bots';
import type { CombineJobView, StartCombineRequest } from '../../api/combine';
import type { ModelInfo, ProjectRecord, SessionRecord } from '../../api/types';
import type { WorkspaceRecord } from '../../api/workspaces';
import type { UiPrefs } from '../../api/uiState';
import { toggleCollapsed } from '../../store/sidebarPrefs';
import type { SidebarActions } from '../sidebar/sidebarActions';
import type { HostShell } from '../../workspace/useHostShell';
import type { UiStateSync } from '../../workspace/useUiStateSync';
import { HostAddRow } from '../sidebar/HostAddRow';
import { SessionModelsContext } from '../sidebar/SessionModelsContext';
import { ShellSidebar } from './ShellSidebar';
import { ServerTabs } from './sidebar/ServerTabs';
import type { useServerTabs } from './useServerTabs';

export interface WorkspaceSidebarPaneProps {
  hostShell: HostShell;
  serverTabs: ReturnType<typeof useServerTabs>;
  /** Whether a server switcher exists at all (`onSelectServer` was provided). */
  switchable: boolean;
  ui: UiStateSync;
  projects: ProjectRecord[];
  workspaces: WorkspaceRecord[];
  sessions: SessionRecord[];
  /** Model catalog, for the session cards' context-window gauge. */
  models?: ModelInfo[];
  activeWorkspaceId: string | null;
  activeSessionId: string | null;
  automationsActive?: boolean;
  memoriesActive?: boolean;
  error: string | null;
  sidebarActions: SidebarActions;
  actions: {
    openWorkspace: (id: string) => void;
    openSession: (sessionId: string, workspaceId: string | null) => void;
    moveSession: (sessionId: string, workspaceId: string) => void;
    openNewWorkspace: (projectId?: string) => void;
  };
  selectServer: (id: string) => void;
  onAddServer: () => void;
  onPair: () => void;
  onManage: () => void;
  onOpenPalette: () => void;
  onRefresh: () => void;
  onAutomations?: () => void;
  onMemories?: () => void;
  onAddProject: () => void;
  onOpenSettings?: () => void;
  /** Opens a worker workspace's session in a new split (E7 P7-U3). */
  onOpenInSplit?: (sessionId: string) => void;
  botsByProject?: ReadonlyMap<string, readonly BotView[]>;
  runningManagedByBot?: ReadonlyMap<string, number>;
  compactingSessionIds?: ReadonlySet<string>;
  botSessionIds?: ReadonlySet<string>;
  botSessionsById?: ReadonlyMap<string, SessionRecord>;
  combineJobs?: readonly CombineJobView[];
  lockedSessionIds?: ReadonlySet<string>;
  onCombineSessions?: (req: StartCombineRequest) => Promise<unknown>;
  onResumeCombine?: (jobId: string) => void;
  onCancelCombine?: (jobId: string) => void;
  onSelectBot?: (bot: BotView) => void;
  onCreateBot?: (projectId: string) => void;
  onNewSession?: (projectId: string) => void;
}

const NO_MODELS: ModelInfo[] = [];

/** Sidebar content of the live workspace: host switcher or host headers, tree, footer. */
export function WorkspaceSidebarPane(p: WorkspaceSidebarPaneProps): ReactNode {
  const hostHeaders = p.hostShell.sections !== undefined;
  const prefs: UiPrefs = p.ui.prefs;
  return (
    <SessionModelsContext.Provider value={p.models ?? NO_MODELS}>
      <ShellSidebar
        hostRow={hostHeaders ? <HostAddRow onAdd={p.onAddServer} onPair={p.onPair} onManage={p.onManage} /> : undefined}
        serverTabs={
          p.switchable &&
          !hostHeaders && (
            <ServerTabs
              tabs={p.serverTabs.tabs}
              mac={p.serverTabs.mac}
              onSelect={p.selectServer}
              onAddServer={p.onAddServer}
              onPair={p.onPair}
              onManage={p.onManage}
            />
          )
        }
        tree={{
          hostSections: p.hostShell.sections,
          hostActions: p.hostShell.actions,
          onSelectHostSession: p.hostShell.onSelectHostSession,
          onSelectHostWorkspace: p.hostShell.onSelectHostWorkspace,
          projects: p.projects,
          workspaces: p.workspaces,
          sessions: p.sessions,
          prefs: prefs.sidebar,
          activeWorkspaceId: p.activeWorkspaceId,
          activeSessionId: p.activeSessionId,
          onSelectWorkspace: p.actions.openWorkspace,
          onSelectSession: (workspaceId, sessionId) => p.actions.openSession(sessionId, workspaceId),
          onOpenInSplit: p.onOpenInSplit,
          actions: p.sidebarActions,
          onDropSession: p.actions.moveSession,
          onToggleCollapsed: (key) => p.ui.update({ prefs: { sidebar: { collapsed: toggleCollapsed(prefs, key).sidebar.collapsed } } }),
          onOpenPalette: p.onOpenPalette,
          onNewWorkspace: p.actions.openNewWorkspace,
          onChangePrefs: (patch) => p.ui.update({ prefs: { sidebar: patch } }),
          botsByProject: p.botsByProject,
          runningManagedByBot: p.runningManagedByBot,
          compactingSessionIds: p.compactingSessionIds,
          botSessionIds: p.botSessionIds,
          botSessionsById: p.botSessionsById,
          combineJobs: p.combineJobs,
          lockedSessionIds: p.lockedSessionIds,
          onCombineSessions: p.onCombineSessions,
          onResumeCombine: p.onResumeCombine,
          onCancelCombine: p.onCancelCombine,
          onSelectBot: p.onSelectBot,
          onCreateBot: p.onCreateBot,
          onNewSession: p.onNewSession,
        }}
        footer={{
          prefs: prefs.sidebar,
          error: p.error,
          automationsActive: p.automationsActive,
          memoriesActive: p.memoriesActive,
          onChangePrefs: (patch) => p.ui.update({ prefs: { sidebar: patch } }),
          onRefresh: p.onRefresh,
          onAutomations: p.onAutomations,
          onMemories: p.onMemories,
          onAddProject: p.onAddProject,
          onOpenSettings: p.onOpenSettings,
        }}
      />
    </SessionModelsContext.Provider>
  );
}
