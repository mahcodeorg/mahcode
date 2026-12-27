import { useMemo } from 'react';
import { apiClientFor } from '../../api/transportFor';
import { EngineStatusContext, useEngineStatus } from '../../session/useEngineStatus';
import { FavoriteModelsContext, useFavoriteModels } from '../../session/useFavoriteModels';
import { useWorkspaceSocket } from '../../workspace/useWorkspaceSocket';
import { Spinner } from '../ui/primitives';
import { WorkspaceInner, type WorkspaceProps } from './WorkspaceInner';

export function Workspace(props: WorkspaceProps) {
  const { server } = props;
  const api = useMemo(() => apiClientFor(server), [server]);
  const favoriteModels = useFavoriteModels(api, server.id);
  const engineStatus = useEngineStatus(api);
  const socket = useWorkspaceSocket(server);

  if (!socket) {
    return (
      <div className="app-shell flex items-center justify-center text-muted">
        <Spinner className="h-5 w-5" />
      </div>
    );
  }
  return (
    <FavoriteModelsContext.Provider value={favoriteModels}>
      <EngineStatusContext.Provider value={engineStatus}>
        <WorkspaceInner {...props} api={api} socket={socket} />
      </EngineStatusContext.Provider>
    </FavoriteModelsContext.Provider>
  );
}
