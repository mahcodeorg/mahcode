// What this phone remembers about notifications, per server. No secrets: the
// device token is not one (the daemon never returns it either), and the
// credentials of removed servers live in the token vault.

import { PUSH_KINDS, type PushKind } from '../api/push';
import type { KeyValueStore, ServerConfig } from '../store/servers';

export interface PushServerPrefs {
  enabled: boolean;
  kinds: PushKind[];
  includeTitle: boolean;
  /** Device row on that daemon, once registered. */
  deviceId?: string;
  /** A registration was sent and its answer never came: the row may exist. */
  unanswered?: PushRowMatch;
  /** What the daemon calls itself on the relay: how a tap finds a server added by address. */
  machineId?: string;
}

/** How this phone's row is told apart from others when its id is not known. */
export interface PushRowMatch {
  appId: string;
  tokenSuffix: string;
}

/** A device row still to be deleted on a server. */
export interface PushRemoval {
  server: ServerConfig;
  /** Absent when the registration's answer was lost: found by `match`. */
  deviceId?: string;
  match?: PushRowMatch;
  /** The server was removed from the app: its credentials are a copy in the vault. */
  forgotten: boolean;
  since: number;
}

export interface PushState {
  servers: Record<string, PushServerPrefs>;
  removals: PushRemoval[];
  /** The phone was asked for a token, and it has not been dropped since. */
  tokenRequested?: boolean;
}

export const PUSH_KEY = 'mahcode.push.v1';

export const DEFAULT_PUSH_PREFS: PushServerPrefs = { enabled: false, kinds: [...PUSH_KINDS], includeTitle: false };

export function loadPushState(store: KeyValueStore | null): PushState {
  try {
    const parsed = JSON.parse(store?.getItem(PUSH_KEY) ?? 'null') as Partial<PushState> | null;
    return {
      servers: parsed?.servers && typeof parsed.servers === 'object' ? parsed.servers : {},
      removals: Array.isArray(parsed?.removals) ? parsed.removals : [],
      tokenRequested: parsed?.tokenRequested === true,
    };
  } catch {
    return { servers: {}, removals: [] };
  }
}

export function savePushState(store: KeyValueStore | null, state: PushState): void {
  try {
    store?.setItem(PUSH_KEY, JSON.stringify(state));
  } catch {
    /* storage unavailable: registration is redone next time */
  }
}
