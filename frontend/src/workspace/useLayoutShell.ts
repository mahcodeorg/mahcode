// Glue between the synced tab layout, the `#/s/<id>` route and the keyboard:
// the focused group's active session tab is the "active session" (§5.3, §8).

import { useCallback, useEffect, useRef } from 'react';
import type { ApiClient } from '../api/http';
import type { SessionRecord } from '../api/types';
import type { MahcodeSocket } from '../api/ws';
import { mostRecentSession } from './sessionPicking';
import { sessionRefs } from './layoutOps';
import { useShellShortcuts } from './useShellShortcuts';
import { useWorkspaceLayout, type WorkspaceLayoutApi } from './useWorkspaceLayout';

interface Options {
  api: ApiClient;
  socket: MahcodeSocket;
  desktop: boolean;
  workspaceId: string | null;
  activeId: string | null;
  sessions: readonly SessionRecord[];
  /** `false` until the session list has loaded (stale tabs are pruned once after). */
  sessionsLoaded: boolean;
  /** Route navigation to a session (or `null`). */
  select: (id: string | null) => void;
  /** A non-session route (automations) owns the main pane: don't pull the route back to the focused tab. */
  suspended?: boolean;
  /** Globally pinned session IDs that must not be overwritten by the preview slot. */
  pinnedSessionIds?: ReadonlySet<string>;
}

export function useLayoutShell(o: Options): WorkspaceLayoutApi | null {
  const { workspaceId, activeId, sessions, select } = o;
  const latest = useRef({ activeId, sessions });
  latest.current = { activeId, sessions };
  const initialSessionId = useCallback(() => {
    const { activeId: id, sessions: all } = latest.current;
    const selected = id ? all.find((s) => s.id === id) : null;
    if (selected && selected.workspace_id === workspaceId) return selected.id;
    return workspaceId ? (mostRecentSession(all, workspaceId)?.id ?? null) : null;
  }, [workspaceId]);
  const shell = useWorkspaceLayout({
    api: o.api,
    socket: o.socket,
    workspaceId,
    initialSessionId,
    pinnedSessionIds: o.pinnedSessionIds,
  });

  // Route <-> layout. A route change (sidebar, palette, hash) opens or focuses the
  // session's tab; a focus change in the layout (tab click, shortcut, remote) updates the route.
  const seen = useRef<{ workspaceId: string; activeId: string | null; focused: string | null } | null>(null);
  const focused = shell?.focusedSessionId ?? null;
  // Route and prune edits wait for the live layout (a cached one is shown first).
  const openSession = shell?.ready ? shell.openSession : undefined;
  const layoutRef = useRef(shell?.layout ?? null);
  layoutRef.current = shell?.layout ?? null;
  const suspended = o.suspended ?? false;
  useEffect(() => {
    if (suspended) return;
    if (!workspaceId || !openSession) {
      seen.current = null;
      return;
    }
    const prev = seen.current;
    seen.current = { workspaceId, activeId, focused };
    const routeChanged = !prev || prev.workspaceId !== workspaceId || prev.activeId !== activeId;
    if (routeChanged) {
      const record = activeId ? latest.current.sessions.find((s) => s.id === activeId) : null;
      const inLayout = !!activeId && !!layoutRef.current && sessionRefs(layoutRef.current).includes(activeId);
      if (activeId && activeId !== focused && (record?.workspace_id === workspaceId || inLayout)) openSession(activeId);
      else if (!activeId && focused) select(focused);
    } else if (focused && focused !== prev.focused && focused !== activeId) {
      select(focused);
    }
  }, [workspaceId, activeId, focused, openSession, select, suspended]);

  // Sessions deleted here or elsewhere leave no dangling tabs.
  const closeSession = shell?.ready ? shell.closeSession : undefined;
  useEffect(
    () =>
      o.socket.onMessage((message) => {
        if (message.kind === 'event' && message.type === 'session_deleted') closeSession?.(message.session_id);
      }),
    [o.socket, closeSession],
  );
  // Tabs of sessions deleted while this client was away: prune once per workspace load.
  const layout = shell?.layout;
  const pruned = useRef<string | null>(null);
  useEffect(() => {
    if (!layout || !closeSession || !o.sessionsLoaded || !workspaceId || pruned.current === workspaceId) return;
    pruned.current = workspaceId;
    const known = new Set(sessions.map((s) => s.id));
    for (const ref of sessionRefs(layout)) if (!known.has(ref)) closeSession(ref);
  }, [layout, closeSession, o.sessionsLoaded, sessions, workspaceId]);

  const on = o.desktop && shell !== null;
  useShellShortcuts({
    'split-right': on ? () => shell.splitFocused('row') : undefined,
    'split-down': on ? () => shell.splitFocused('column') : undefined,
    'close-tab': on ? shell.closeFocused : undefined,
    'reopen-tab': on ? shell.reopenClosed : undefined,
    'next-group': on ? () => shell.cycleGroup(1) : undefined,
    'prev-group': on ? () => shell.cycleGroup(-1) : undefined,
    'next-tab': on ? () => shell.cycleTab(1) : undefined,
    'prev-tab': on ? () => shell.cycleTab(-1) : undefined,
  });
  return shell;
}
