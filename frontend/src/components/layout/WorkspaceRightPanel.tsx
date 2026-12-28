import { Suspense, lazy, useMemo } from 'react';
import type { ApiClient } from '../../api/http';
import type { RightPanelTab } from '../../api/uiState';

const RightPanel = lazy(() => import('../review/RightPanel').then((m) => ({ default: m.RightPanel })));

/** Lazy-loaded review panel of the active workspace. */
export function WorkspaceRightPanel({
  workspaceId,
  api,
  baseBranch,
  initialTab,
  onClose,
  onSendToAgent,
  focusedSessionId,
  onOpenSession,
}: {
  workspaceId: string;
  api: ApiClient;
  baseBranch?: string;
  initialTab: RightPanelTab;
  onClose: () => void;
  onSendToAgent?: (text: string) => void;
  /** Session that "Send notes" / "Fix checks" target; none → the server starts a new one. */
  focusedSessionId?: string | null;
  onOpenSession?: (sessionId: string) => void;
}) {
  const client = useMemo(() => api.workspaceClient(), [api]);
  return (
    <Suspense fallback={null}>
      <RightPanel
        key={workspaceId}
        workspaceId={workspaceId}
        client={client}
        baseBranch={baseBranch}
        initialTab={initialTab}
        onClose={onClose}
        onSendToAgent={onSendToAgent}
        focusedSessionId={focusedSessionId}
        onOpenSession={onOpenSession}
      />
    </Suspense>
  );
}
