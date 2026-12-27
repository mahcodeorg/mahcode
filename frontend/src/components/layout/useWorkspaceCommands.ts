// Workspace-level slash-command actions (`/new`, `/sessions`, `/refresh-models`,
// `/exit`) plus the refreshed model catalog they produce.

import { useCallback, useEffect, useMemo, useState } from 'react';
import type { ApiClient } from '../../api/http';
import type { ModelInfo, SessionRecord } from '../../api/types';
import type { WorkspaceCommandActions } from '../session/useSlashCommands';

/** Open the sidebar search pill (it launches the command palette) once the sidebar has rendered. */
function focusSessionSearch() {
  requestAnimationFrame(() => {
    const pills = [...document.querySelectorAll<HTMLElement>('[data-sidebar-search]')];
    pills.find((el) => el.offsetParent !== null)?.click();
  });
}

export function useWorkspaceCommands({
  api,
  baseModels,
  active,
  upsertSession,
  select,
  openDraft,
  revealSidebar,
  exit,
}: {
  api: ApiClient;
  baseModels: ModelInfo[];
  active: SessionRecord | null;
  upsertSession: (session: SessionRecord) => void;
  select: (id: string | null) => void;
  /** `/new`: open an unsent draft beside the current session. */
  openDraft: (session: SessionRecord) => void;
  /** Open the mobile drawer / expand the collapsed desktop sidebar. */
  revealSidebar: () => void;
  exit: () => void;
}): { commands: WorkspaceCommandActions; models: ModelInfo[] } {
  const [refreshed, setRefreshed] = useState<ModelInfo[] | null>(null);
  // A newer list from the workspace replaces what `/refresh-models` returned.
  useEffect(() => setRefreshed(null), [baseModels]);

  const newSession = useCallback(async () => {
    if (!active?.project_id && !active?.workspace_id) throw new Error('current session has no project');
    openDraft(active);
  }, [active, openDraft]);

  const handoff = useCallback(
    async (
      model?: string,
      overrideCurrent?: boolean,
      onEvent?: (event: import('../../api/types').HandoffStreamEvent) => void,
    ) => {
      if (!active) throw new Error('no active session');
      const result = await api.handoffSessionStream(
        active.id,
        model,
        (event) => onEvent?.(event),
        overrideCurrent,
      );
      upsertSession(result.session);
      select(result.session.id);
    },
    [api, active, upsertSession, select],
  );

  const showSessions = useCallback(() => {
    revealSidebar();
    focusSessionSearch();
  }, [revealSidebar]);

  const refreshModels = useCallback(async () => {
    await api.refreshModels();
    const models = await api.listModels();
    setRefreshed(models);
    return models.length;
  }, [api]);

  const commands = useMemo(
    () => ({ newSession, handoff, showSessions, refreshModels, exit }),
    [newSession, handoff, showSessions, refreshModels, exit],
  );
  return { commands, models: refreshed ?? baseModels };
}
