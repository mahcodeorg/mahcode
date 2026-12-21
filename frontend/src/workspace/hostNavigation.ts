// Opening a session that lives on another host: remember it as that host's
// last session, switch the active host, and the new shell restores it on
// mount. One click, no prompt. Same-host clicks just select.

import type { KeyValueStore } from '../store/servers';
import { rememberSession } from '../store/lastSession';

export interface OpenOnHostDeps {
  activeHostId: string;
  store: KeyValueStore | null;
  switchHost: (hostId: string) => void;
  select: (workspaceId: string, sessionId: string) => void;
}

export function openSessionOnHost(deps: OpenOnHostDeps, hostId: string, workspaceId: string, sessionId: string): void {
  if (hostId === deps.activeHostId) {
    deps.select(workspaceId, sessionId);
    return;
  }
  rememberSession(deps.store, hostId, sessionId);
  deps.switchHost(hostId);
}

/** Workspace click on another host: switch only; the host restores its last session. */
export function openWorkspaceOnHost(
  deps: OpenOnHostDeps,
  hostId: string,
  workspaceId: string,
  firstSessionId: string | null,
  openWorkspace: (workspaceId: string) => void,
): void {
  if (hostId === deps.activeHostId) {
    openWorkspace(workspaceId);
    return;
  }
  rememberSession(deps.store, hostId, firstSessionId);
  deps.switchHost(hostId);
}

let pendingEdit: string | null = null;

/** "Edit server" on a non-active host: switch first, the new shell opens the editor. */
export function requestEditOnMount(hostId: string): void {
  pendingEdit = hostId;
}

export function consumeEditRequest(hostId: string): boolean {
  if (pendingEdit !== hostId) return false;
  pendingEdit = null;
  return true;
}
