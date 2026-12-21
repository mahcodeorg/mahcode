// The unsent "new session" draft shown in the main pane. It lives only on the
// client: navigating away from it discards it, sending the first message
// creates the real session (see `createDraftSession`).

import { useCallback, useEffect, useRef, useState } from 'react';
import type { SessionRecord } from '../api/types';
import type { WorkspaceRecord } from '../api/workspaces';
import {
  draftBesideSession,
  draftInProject,
  draftInWorkspace,
  draftNavigation,
  type NavSnapshot,
  type SessionDraft,
} from '../session/draftSession';

interface Options {
  workspaces: readonly WorkspaceRecord[];
  /** Highlights the workspace in the sidebar when a draft opens in it. */
  setActiveWorkspace: (id: string | null) => void;
  nav: NavSnapshot;
}

export interface SessionDraftApi {
  draft: SessionDraft | null;
  openInWorkspace: (workspaceId: string, model?: string | null) => void;
  openInProject: (projectId: string) => void;
  openBeside: (session: Pick<SessionRecord, 'workspace_id' | 'project_id'>) => void;
  discard: () => void;
}

export function useSessionDraft({ workspaces, setActiveWorkspace, nav }: Options): SessionDraftApi {
  const [draft, setDraft] = useState<SessionDraft | null>(null);
  const latest = useRef(nav);
  latest.current = nav;
  const base = useRef<NavSnapshot>(nav);

  const open = useCallback(
    (next: SessionDraft) => {
      base.current = latest.current;
      setDraft(next);
      if (next.workspaceId) setActiveWorkspace(next.workspaceId);
    },
    [setActiveWorkspace],
  );
  const discard = useCallback(() => setDraft(null), []);

  // Tab clicks, remote layout changes and route changes leave the draft.
  useEffect(() => {
    if (!draft) return;
    const action = draftNavigation(base.current, nav);
    if (action === 'discard') setDraft(null);
    else if (action === 'rebase') base.current = nav;
  }, [draft, nav]);

  return {
    draft,
    openInWorkspace: useCallback(
      (id: string, model?: string | null) => open({ ...draftInWorkspace(workspaces, id), model: model ?? null }),
      [open, workspaces],
    ),
    openInProject: useCallback((id: string) => open(draftInProject(workspaces, id)), [open, workspaces]),
    openBeside: useCallback(
      (session) => {
        const next = draftBesideSession(workspaces, session);
        if (next) open(next);
      },
      [open, workspaces],
    ),
    discard,
  };
}
