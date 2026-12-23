import { Suspense, lazy } from 'react';
import type { UiPrefsAccess } from '../settings/settingsTypes';
import type { SettingsSectionId } from '../settings/settingsNav';
import type { ApiClient } from '../../api/http';
import type { ModelInfo, ProjectRecord } from '../../api/types';
import type { ConnectionState, MahcodeSocket } from '../../api/ws';
import type { AuthView } from '../../session/useAuthState';
import type { ServerConfig, ServerDraft } from '../../store/servers';
import type { NewWorkspaceDialogState } from '../../workspace/useShellActions';
import type { CreateWorkspaceRequest } from '../../api/workspaces';
import { NewWorkspaceDialog } from '../sidebar/NewWorkspaceDialog';
import { CommandPalette, type PaletteItem } from '../palette/CommandPalette';

const NewSessionDialog = lazy(() => import('./NewSessionDialog').then((m) => ({ default: m.NewSessionDialog })));
const RelayDevices = lazy(() => import('../servers/RelayDevices').then((m) => ({ default: m.RelayDevices })));
const ServerForm = lazy(() => import('../servers/ServerForm').then((m) => ({ default: m.ServerForm })));
const SettingsDialog = lazy(() => import('../settings/SettingsDialog').then((m) => ({ default: m.SettingsDialog })));

export interface WorkspaceDialogsProps {
  api: ApiClient;
  socket: MahcodeSocket;
  server: ServerConfig;
  version: string;
  connection: ConnectionState;
  auth: AuthView;
  relayed: boolean;
  projects: ProjectRecord[];
  models: ModelInfo[];
  activeProjectId?: string;
  paletteOpen: boolean;
  paletteItems: PaletteItem[];
  onClosePalette: () => void;
  newWorkspace: NewWorkspaceDialogState;
  onSubmitNewWorkspace: (request: CreateWorkspaceRequest, projectId: string) => void | Promise<void>;
  onCloseNewWorkspace: () => void;
  creating: null | 'session' | 'project';
  onCloseCreating: () => void;
  onSessionPicked: (projectId: string) => void;
  onProjectCreated: () => void;
  addingServer: boolean;
  onCloseAddServer: () => void;
  onAddServer?: (draft: ServerDraft) => void;
  editingServer: boolean;
  onCloseEditServer: () => void;
  onUpdateServer: (draft: ServerDraft) => void;
  settingsOpen: boolean;
  settingsInitialSection?: SettingsSectionId;
  ui?: UiPrefsAccess;
  activeSessionId?: string | null;
  onOpenAutomations?: () => void;
  onCloseSettings: () => void;
  onManageServers: () => void;
}

/** Palette, new-workspace dialog and the lazily loaded modal dialogs. */
export function WorkspaceDialogs(p: WorkspaceDialogsProps) {
  const { server } = p;
  return (
    <>
      <CommandPalette open={p.paletteOpen} items={p.paletteItems} onClose={p.onClosePalette} />
      <NewWorkspaceDialog
        open={p.newWorkspace.open}
        projects={p.projects}
        selectedProjectId={p.newWorkspace.projectId ?? p.activeProjectId}
        pending={p.newWorkspace.pending}
        error={p.newWorkspace.error}
        onSubmit={p.onSubmitNewWorkspace}
        onCancel={p.onCloseNewWorkspace}
      />
      <Suspense fallback={null}>
        {p.creating && (
          <NewSessionDialog
            api={p.api}
            projects={p.projects}
            defaultProjectId={p.activeProjectId}
            registerProject={p.creating === 'project'}
            onClose={p.onCloseCreating}
            onPicked={p.onSessionPicked}
            onProjectCreated={p.onProjectCreated}
          />
        )}
        {p.addingServer && (
          <ServerForm
            onClose={p.onCloseAddServer}
            onSave={(draft) => {
              p.onCloseAddServer();
              p.onAddServer?.(draft);
            }}
          />
        )}
        {p.editingServer && p.relayed && <RelayDevices api={p.api} serverName={server.name} onClose={p.onCloseEditServer} />}
        {p.editingServer && !p.relayed && (
          <ServerForm
            initial={server}
            notice={p.auth.state.kind === 'token_rejected' ? 'The server rejected this token. Enter a valid token to reconnect.' : undefined}
            onClose={p.onCloseEditServer}
            onSave={(draft) => {
              p.onCloseEditServer();
              p.onUpdateServer(draft);
            }}
          />
        )}
        {p.settingsOpen && (
          <SettingsDialog
            server={server}
            version={p.version}
            connection={p.connection}
            api={p.api}
            socket={p.socket}
            models={p.models}
            projects={p.projects}
            ui={p.ui}
            activeSessionId={p.activeSessionId}
            onOpenAutomations={p.onOpenAutomations}
            onClose={p.onCloseSettings}
            onManageServers={p.onManageServers}
            initialSection={p.settingsInitialSection}
          />
        )}
      </Suspense>
    </>
  );
}
