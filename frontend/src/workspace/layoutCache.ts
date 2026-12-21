// Last known tab layout per workspace, kept for the life of the page. Switching
// workspaces renders the cached layout at once while the fresh copy loads, so
// the main pane does not drop to the untabbed view (with its header) for a moment.

import type { WorkspaceLayout } from '../api/uiState';
import { getWorkspaceLayout, type WorkspaceHttpClient } from '../api/workspacesHttp';

const cache = new Map<string, WorkspaceLayout>();

export function cachedLayout(workspaceId: string | null): WorkspaceLayout | null {
  return workspaceId ? (cache.get(workspaceId) ?? null) : null;
}

export function rememberLayout(workspaceId: string, layout: WorkspaceLayout): void {
  cache.set(workspaceId, layout);
}

/** Loads the layouts of `workspaceIds` not cached yet, in the background. */
export function prefetchLayouts(client: WorkspaceHttpClient, workspaceIds: readonly string[]): void {
  for (const id of workspaceIds) {
    if (cache.has(id)) continue;
    getWorkspaceLayout(client, id)
      .then((doc) => {
        if (doc.layout && !cache.has(id)) cache.set(id, doc.layout);
      })
      .catch(() => undefined);
  }
}

/** Test hook. */
export function clearLayoutCache(): void {
  cache.clear();
}
