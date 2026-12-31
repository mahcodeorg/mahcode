// A tapped notification: which session on which paired server it is about.

import { needsToken, type ServerConfig } from '../store/servers';

export interface PushTarget {
  sessionId: string;
  machineId: string;
}

/** Window event asking the open workspace to show a session (detail = id). */
export const OPEN_SESSION_EVENT = 'mahcode:open-session';

/** The custom fields of a notification, or null when it names no session. */
export function parsePushData(data: unknown): PushTarget | null {
  if (!data || typeof data !== 'object') return null;
  const { session_id, machine_id } = data as Record<string, unknown>;
  if (typeof session_id !== 'string' || !/^[0-9a-f-]{36}$/i.test(session_id)) return null;
  if (typeof machine_id !== 'string' || !machine_id) return null;
  return { sessionId: session_id, machineId: machine_id };
}

/** The paired server of that machine, preferring one that can be used at once. */
export function serverForMachine(servers: ServerConfig[], machineId: string): ServerConfig | undefined {
  const matches = servers.filter((s) => s.kind === 'relay' && s.relay?.machineId === machineId);
  return matches.find((s) => !needsToken(s)) ?? matches[0];
}

export function requestOpenSession(sessionId: string): void {
  window.dispatchEvent(new CustomEvent<string>(OPEN_SESSION_EVENT, { detail: sessionId }));
}
