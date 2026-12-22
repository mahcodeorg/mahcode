// Server-synced tab/split layout of the active workspace (§5.3, §4.7): load
// `GET /layout`, edit through pure ops, persist via `LayoutSyncClient`, and
// apply `workspace_layout_changed` events from other devices.

import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import type { ApiClient } from '../api/http';
import type { WorkspaceLayout } from '../api/uiState';
import { getWorkspaceLayout } from '../api/workspacesHttp';
import type { MahcodeSocket } from '../api/ws';
import {
  activateTab,
  closeTab,
  createDefaultSessionLayout,
  createEmptyLayout,
  focusGroup,
  moveTab,
  setSplitRatio,
} from '../layout/model';
import { LayoutSyncClient } from '../layout/sync';
import { cachedLayout, rememberLayout } from './layoutCache';
import { newId } from '../lib/id';
import {
  closeFocusedOp,
  closeSessionOp,
  closedTabOf,
  cycleGroupOp,
  cycleTabOp,
  focusedSessionId,
  openSessionOp,
  openTerminalOp,
  openViewTabOp,
  replacePreviewSessionOp,
  splitFocusedOp,
  splitTabOp,
  type ClosedTab,
  type LayoutOp,
  type SplitDir,
} from './layoutOps';

const CLOSED_STACK_LIMIT = 20;

export interface WorkspaceLayoutApi {
  workspaceId: string;
  layout: WorkspaceLayout;
  /** False while `layout` is the cached copy and the live one is still loading (edits are dropped). */
  ready: boolean;
  focusedSessionId: string | null;
  openSession: (sessionId: string, opts?: { split?: boolean; groupId?: string }) => void;
  /** Show a project terminal as a top-level tab. */
  openTerminal: (terminalId: string, opts?: { title?: string; groupId?: string }) => void;
  /** Open or focus a built-in panel tab (`memories` or `automations`). */
  openViewTab?: (kind: 'memories' | 'automations', opts?: { title?: string; groupId?: string }) => void;
  activateTab: (groupId: string, tabId: string) => void;
  focusGroup: (groupId: string) => void;
  closeTab: (tabId: string) => void;
  closeFocused: () => void;
  closeSession: (sessionId: string) => void;
  reopenClosed: () => void;
  splitFocused: (dir: SplitDir) => void;
  splitTab: (tabId: string, dir: SplitDir) => void;
  reorderTab: (tabId: string, groupId: string, index: number) => void;
  setRatio: (path: readonly ('a' | 'b')[], ratio: number) => void;
  cycleGroup: (delta: 1 | -1) => void;
  cycleTab: (delta: 1 | -1) => void;
}

interface Options {
  api: ApiClient;
  socket: MahcodeSocket;
  workspaceId: string | null;
  /** Session to open when the workspace has no saved layout (selected, else most recent). */
  initialSessionId: () => string | null;
  /** Globally pinned session IDs that must not be overwritten by the preview slot. */
  pinnedSessionIds?: ReadonlySet<string>;
}

interface Loaded {
  workspaceId: string;
  layout: WorkspaceLayout;
}

/** Returns `null` while loading, without a workspace, or when the daemon has no layout endpoint. */
export function useWorkspaceLayout({
  api,
  socket,
  workspaceId,
  initialSessionId,
  pinnedSessionIds,
}: Options): WorkspaceLayoutApi | null {
  const [loaded, setLoaded] = useState<Loaded | null>(null);
  const syncRef = useRef<LayoutSyncClient | null>(null);
  const layoutRef = useRef<WorkspaceLayout | null>(null);
  const closedRef = useRef<ClosedTab[]>([]);
  const initialRef = useRef(initialSessionId);
  initialRef.current = initialSessionId;
  const pinnedRef = useRef(pinnedSessionIds);
  pinnedRef.current = pinnedSessionIds;
  // Until this workspace's layout loads, show its last known one (no flash of the untabbed view).
  const ready = !!loaded && loaded.workspaceId === workspaceId;
  const layout = ready ? loaded.layout : cachedLayout(workspaceId);
  layoutRef.current = layout;

  useEffect(() => {
    setLoaded(null);
    syncRef.current = null;
    closedRef.current = [];
    if (!workspaceId) return;
    let cancelled = false;
    const client = api.workspaceClient();
    const publish = (next: WorkspaceLayout) => {
      layoutRef.current = next;
      rememberLayout(workspaceId, next);
      setLoaded({ workspaceId, layout: next });
    };
    getWorkspaceLayout(client, workspaceId)
      .then((doc) => {
        if (cancelled) return;
        const sync = new LayoutSyncClient({
          workspaceId,
          client,
          initialRevision: doc.revision,
          initialLayout: doc.layout,
          onChange: (next) => {
            if (next && !cancelled) publish(next);
          },
        });
        syncRef.current = sync;
        if (doc.layout) return publish(doc.layout);
        const sessionId = initialRef.current();
        if (!sessionId) return publish(createEmptyLayout());
        const initial = createDefaultSessionLayout(sessionId, `tab-${newId()}`, `group-${newId().slice(0, 8)}`);
        publish(initial);
        sync.update(initial);
      })
      .catch(() => undefined);
    const off = socket.onMessage((message) => {
      if (message.kind !== 'event' || message.type !== 'workspace_layout_changed' || message.workspace_id !== workspaceId) return;
      const sync = syncRef.current;
      if (!sync) return;
      if (message.layout !== undefined) sync.applyRemote(message.revision, message.layout);
      else
        getWorkspaceLayout(client, workspaceId)
          .then((doc) => sync.applyRemote(doc.revision, doc.layout))
          .catch(() => undefined);
    });
    return () => {
      cancelled = true;
      off();
      const sync = syncRef.current;
      syncRef.current = null;
      sync?.flushNow().catch(() => undefined);
      sync?.dispose();
    };
  }, [api, socket, workspaceId]);

  const apply = useCallback(
    (op: LayoutOp) => {
      const sync = syncRef.current;
      const current = layoutRef.current;
      if (!sync || !current || !workspaceId) return;
      const next = op(current);
      if (next === current) return;
      layoutRef.current = next;
      rememberLayout(workspaceId, next);
      setLoaded({ workspaceId, layout: next });
      sync.update(next, (base) => op(base ?? current));
    },
    [workspaceId],
  );

  return useMemo(() => {
    if (!layout || !workspaceId) return null;
    const ids = () => ({ tabId: `tab-${newId()}`, groupId: `group-${newId().slice(0, 8)}` });
    const remember = (tabId: string) => {
      const current = layoutRef.current;
      const closed = current ? closedTabOf(current, tabId) : null;
      if (closed) closedRef.current = [...closedRef.current, closed].slice(-CLOSED_STACK_LIMIT);
    };
    return {
      workspaceId,
      layout,
      ready,
      focusedSessionId: focusedSessionId(layout),
      openSession: (sessionId, opts) =>
        apply(
          opts?.split
            ? openSessionOp(sessionId, ids(), opts)
            : replacePreviewSessionOp(sessionId, ids(), { ...opts, pinnedSessionIds: pinnedRef.current }),
        ),
      openTerminal: (terminalId, opts) => apply(openTerminalOp(terminalId, ids(), opts)),
      openViewTab: (kind, opts) => apply(openViewTabOp(kind, ids(), opts)),
      activateTab: (groupId, tabId) => apply((l) => activateTab(l, groupId, tabId)),
      focusGroup: (groupId) => apply((l) => focusGroup(l, groupId)),
      closeTab: (tabId) => {
        remember(tabId);
        apply((l) => closeTab(l, tabId));
      },
      closeFocused: () => {
        const current = layoutRef.current;
        const group = current?.groups[current.active_group_id];
        if (group?.active_tab_id) remember(group.active_tab_id);
        apply(closeFocusedOp());
      },
      closeSession: (sessionId) => apply(closeSessionOp(sessionId)),
      reopenClosed: () => {
        const last = closedRef.current.at(-1);
        if (!last) return;
        closedRef.current = closedRef.current.slice(0, -1);
        apply(openSessionOp(last.ref, ids()));
      },
      splitFocused: (dir) => apply(splitFocusedOp(dir, ids().groupId)),
      splitTab: (tabId, dir) => apply(splitTabOp(tabId, dir, ids().groupId)),
      reorderTab: (tabId, groupId, index) => apply((l) => moveTab(l, tabId, groupId, index)),
      setRatio: (path, ratio) => apply((l) => setSplitRatio(l, path, ratio)),
      cycleGroup: (delta) => apply(cycleGroupOp(delta)),
      cycleTab: (delta) => apply(cycleTabOp(delta)),
    };
  }, [layout, ready, workspaceId, apply]);
}
