// A tapped notification: which session on which paired server it is about.

import { getAuthState } from '../store/authState';
import { needsToken, type ServerConfig } from '../store/servers';

const NIL_ID = '00000000-0000-0000-0000-000000000000';

export interface PushTarget {
  sessionId: string;
  machineId: string;
}

/** Window event telling the open workspace that a session is waiting for it. */
export const OPEN_SESSION_EVENT = 'mahcode:open-session';

/** The custom fields of a notification, or null when it names no session. */
export function parsePushData(data: unknown): PushTarget | null {
  if (!data || typeof data !== 'object') return null;
  const { session_id, machine_id, kind } = data as Record<string, unknown>;
  // A test push names no session: it only opens the app.
  if (kind === 'test') return null;
  if (typeof session_id !== 'string' || !/^[0-9a-f-]{36}$/i.test(session_id) || session_id === NIL_ID) return null;
  if (typeof machine_id !== 'string' || !machine_id) return null;
  return { sessionId: session_id, machineId: machine_id };
}

/**
 * The paired server of that machine. `known` has the machine ids servers told at
 * registration, which is how one added by address is found. A relay entry wins
 * when it can be used.
 */
export function serverForMachine(
  servers: ServerConfig[],
  machineId: string,
  known: Record<string, string | undefined> = {},
): ServerConfig | undefined {
  const paired = (s: ServerConfig) => s.kind === 'relay' && s.relay?.machineId === machineId;
  const matches = servers.filter((s) => paired(s) || (s.kind !== 'relay' && known[s.id] === machineId));
  const usable = (s: ServerConfig) => !needsToken(s) && getAuthState(s.id).kind !== 'token_rejected';
  return matches.find((s) => paired(s) && usable(s)) ?? matches.find(usable) ?? matches[0];
}

/** How long a tapped session waits for its workspace (a token may have to be typed). */
const PENDING_MS = 5 * 60_000;

let pending: { serverId: string; sessionId: string; at: number } | null = null;

/** Keeps the session until the workspace of its server takes it, now or when it mounts. */
export function requestOpenSession(serverId: string, sessionId: string): void {
  pending = { serverId, sessionId, at: Date.now() };
  window.dispatchEvent(new Event(OPEN_SESSION_EVENT));
}

export function pendingOpenSession(serverId: string): string | null {
  if (!pending || pending.serverId !== serverId || Date.now() - pending.at > PENDING_MS) return null;
  return pending.sessionId;
}

/** The workspace showed it (or found it gone), or the person went elsewhere. */
export function dropOpenSession(sessionId?: string): void {
  if (!sessionId || pending?.sessionId === sessionId) pending = null;
}
