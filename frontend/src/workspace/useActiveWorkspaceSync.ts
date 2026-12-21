import { useCallback, useEffect } from 'react';
import type { UiStateSync } from './useUiStateSync';

/** Keeps the synced active workspace on the open session's workspace; returns the setter. */
export function useActiveWorkspaceSync(ui: UiStateSync, sessionWorkspaceId: string | null | undefined) {
  const setActiveWorkspace = useCallback(
    (id: string | null) => ui.update({ active_workspace_id: id }),
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [ui.update],
  );
  useEffect(() => {
    if (ui.ready && sessionWorkspaceId && sessionWorkspaceId !== ui.activeWorkspaceId) setActiveWorkspace(sessionWorkspaceId);
  }, [ui.ready, sessionWorkspaceId, ui.activeWorkspaceId, setActiveWorkspace]);
  return setActiveWorkspace;
}
