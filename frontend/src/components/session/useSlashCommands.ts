// Executes slash commands typed in the composer. Behavior mirrors
// crates/mahcode-tui/src/app_modal.rs::handle_slash_command, mapped to web UI.

import { useCallback } from 'react';
import { parseSlashCommand, parseWatchdogArg } from '../../lib/commands';
import type { SessionController } from '../../session/useSession';
import { watchdogLabel, type WatchdogStatus } from '../../session/telemetry';

/** Workspace-level actions a session view cannot perform on its own. */
export interface WorkspaceCommandActions {
  /** `/new`: create a session in the same project and open it. */
  newSession: () => Promise<void>;
  /** `/handoff`: summarize current session and open a new session (or replace current) in the same project. */
  handoff: (
    model?: string,
    overrideCurrent?: boolean,
    onEvent?: (event: import('../../api/types').HandoffStreamEvent) => void,
  ) => Promise<void>;
  /** `/sessions`: reveal the session list and focus its search. */
  showSessions: () => void;
  /** `/refresh-models`: POST /api/models/refresh then reload the catalog; resolves to the model count. */
  refreshModels: () => Promise<number>;
  /** `/exit`: leave this server and return to the server list. */
  exit: () => void;
}

export interface SessionCommandUi {
  openModelPicker: () => void;
  openHandoff: () => void;
  openHelp: () => void;
  openRename: () => void;
  openDelete: () => void;
  rename: (title: string) => void;
}

export function useSlashCommands({
  session,
  model,
  watchdog,
  workspace,
  ui,
}: {
  session: SessionController;
  model: string | null;
  watchdog: WatchdogStatus | null;
  workspace: WorkspaceCommandActions;
  ui: SessionCommandUi;
}): (content: string) => boolean {
  const { notify } = session;
  const running = session.state.running;
  const compacting = session.state.compacting;

  return useCallback(
    (content: string) => {
      const parsed = parseSlashCommand(content);
      if (!parsed) return false;
      if (parsed.kind === 'unknown') {
        notify(`Unknown command '${parsed.raw}'. Type /help for available commands.`);
        return true;
      }
      if (compacting && ['model', 'compact', 'handoff'].includes(parsed.name)) {
        notify(`/${parsed.name} is available once the compaction finishes.`);
        return true;
      }
      switch (parsed.name) {
        case 'model':
          ui.openModelPicker();
          break;
        case 'sessions':
          workspace.showSessions();
          break;
        case 'new':
          workspace.newSession().catch((e: Error) => notify(`Could not create a session: ${e.message}`, 'error'));
          break;
        case 'help':
          ui.openHelp();
          break;
        case 'clear':
          session.clear();
          break;
        case 'exit':
          workspace.exit();
          break;
        case 'refresh-models':
          notify('Refreshing model providers...');
          workspace
            .refreshModels()
            .then((count) => notify(`Model providers refreshed (${count} models).`))
            .catch((e: Error) => notify(`Model refresh failed: ${e.message}`, 'error'));
          break;
        case 'compact':
          if (running) notify('Run /compact after generation finishes');
          else if (!session.compact(model)) notify('Not connected; compaction was not requested.', 'error');
          break;
        case 'handoff':
          ui.openHandoff();
          break;
        case 'watchdog': {
          const enabled = parseWatchdogArg(parsed.arg);
          if (enabled === null) {
            notify(`Usage: /watchdog on|off (currently ${watchdogLabel(watchdog)})`);
          } else if (session.setWatchdogEnabled(enabled)) {
            notify(`Watchdog ${enabled ? 'enable' : 'disable'} requested.`);
          } else {
            notify('Not connected; watchdog setting was not changed.', 'error');
          }
          break;
        }
        case 'rename':
          if (parsed.arg) ui.rename(parsed.arg);
          else ui.openRename();
          break;
        case 'delete':
          ui.openDelete();
          break;
      }
      return true;
    },
    [notify, running, compacting, session, model, watchdog, workspace, ui],
  );
}
