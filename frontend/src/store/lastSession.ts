// Per-server "last opened session", so switching servers (or relaunching the
// app) reopens the session the user last had open *on that server* instead of
// carrying another server's session id over in the URL hash.

import type { KeyValueStore } from './servers';

const PREFIX = 'mahcode.lastSession.v1.';
const SESSION_ID = /^[0-9a-f-]{36}$/i;

/** Last session opened on `serverId`, or null (none, cleared, or unreadable). */
export function lastSessionFor(store: KeyValueStore | null, serverId: string): string | null {
  try {
    const value = store?.getItem(PREFIX + serverId) ?? null;
    return value && SESSION_ID.test(value) ? value : null;
  } catch {
    return null;
  }
}

/** Remember (or with `null`, forget) the session open on `serverId`. */
export function rememberSession(store: KeyValueStore | null, serverId: string, sessionId: string | null): void {
  try {
    if (sessionId) store?.setItem(PREFIX + serverId, sessionId);
    else store?.removeItem(PREFIX + serverId);
  } catch {
    /* storage full or blocked: only a convenience */
  }
}

/**
 * Session to open when a server's workspace mounts: the one last opened on
 * this server. The URL hash is only a fallback for a server with no memory
 * (e.g. a shared `#/s/<id>` link to the daemon-served web UI).
 */
export function initialSession(store: KeyValueStore | null, serverId: string, hashSession: string | null): string | null {
  return lastSessionFor(store, serverId) ?? hashSession;
}

/**
 * Whether `activeId` should be dropped once the session list has loaded: it
 * does not exist on this server (deleted, or an id from another server).
 */
export function isStaleSession(activeId: string | null, loadedIds: readonly string[] | null): boolean {
  return !!activeId && loadedIds !== null && !loadedIds.includes(activeId);
}
