// Workspace-level slash-command actions (`/new`, `/sessions`, `/refresh-models`,
// `/exit`) plus the refreshed model catalog they produce.

import { useCallback, useMemo, useState } from 'react';
import type { ApiClient } from '../../api/http';
import type { ModelInfo, SessionRecord } from '../../api/types';
import { createSessionIn } from '../../session/newSession';
import type { WorkspaceCommandActions } from '../session/useSlashCommands';

/** Focus the session list's search field once the sidebar/drawer has rendered. */
function focusSessionSearch() {
  requestAnimationFrame(() => {
    const visible = [...document.querySelectorAll<HTMLInputElement>('aside input')].filter((el) => el.offsetParent !== null);
    const search = visible.find((el) => el.type === 'search' || /search/i.test(`${el.placeholder} ${el.getAttribute('aria-label') ?? ''}`));
    search?.focus();
  });
}

export function useWorkspaceCommands({
  api,
  baseModels,
  active,
  upsertSession,
  select,
  revealSidebar,
  exit,
}: {
  api: ApiClient;
  baseModels: ModelInfo[];
  active: SessionRecord | null;
  upsertSession: (session: SessionRecord) => void;
  select: (id: string | null) => void;
  /** Open the mobile drawer / expand the collapsed desktop sidebar. */
  revealSidebar: () => void;
  exit: () => void;
}): { commands: WorkspaceCommandActions; models: ModelInfo[] } {
  const [refreshed, setRefreshed] = useState<ModelInfo[] | null>(null);
  const projectId = active?.project_id ?? null;

  const newSession = useCallback(async () => {
    if (!projectId) throw new Error('current session has no project');
    const session = await createSessionIn(api, projectId);
    upsertSession(session);
    select(session.id);
  }, [api, projectId, upsertSession, select]);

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
