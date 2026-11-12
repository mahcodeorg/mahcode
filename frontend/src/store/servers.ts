// Persisted list of mahcode daemons the user can connect to.
//
// All storage access goes through a `KeyValueStore` (localStorage in the app,
// an in-memory map in tests) and every read/write is wrapped in try/catch:
// private windows, cleared site data, or a full quota must never crash the UI.

import { newId } from '../lib/id';
import { TOKEN_TRANSPORT_MESSAGE, canSendToken } from './tokenPolicy';

export interface ServerConfig {
  id: string;
  name: string;
  /** Normalized base URL without trailing slash, e.g. `http://192.168.1.10:4040`. */
  baseUrl: string;
  /**
   * Optional bearer token sent as `Authorization: Bearer <token>`. Runtime only:
   * it is never written to the server list, only to the token vault.
   */
  token?: string;
  /** Persist the token on this device (secure storage on Android, localStorage on web). */
  rememberToken?: boolean;
  /** A token was configured; when `token` is missing it must be re-entered. */
  hasToken?: boolean;
}

export interface ServerDraft {
  name: string;
  baseUrl: string;
  token?: string;
  rememberToken?: boolean;
}

export interface KeyValueStore {
  getItem(key: string): string | null;
  setItem(key: string, value: string): void;
  removeItem(key: string): void;
}

export const SERVERS_KEY = 'mahcode.servers.v1';
export const SELECTED_SERVER_KEY = 'mahcode.selectedServer.v1';
const LAST_MODEL_PREFIX = 'mahcode.lastModel.v1.';

/** Best-effort access to `window.localStorage`; `null` when unavailable. */
export function browserStore(): KeyValueStore | null {
  try {
    if (typeof window === 'undefined') return null;
    return window.localStorage;
  } catch {
    return null;
  }
}

/** Trim, default the scheme to http, and strip trailing slashes. */
export function normalizeBaseUrl(input: string): string {
  let url = input.trim();
  if (!url) return '';
  if (!/^[a-z][a-z0-9+.-]*:\/\//i.test(url)) url = `http://${url}`;
  return url.replace(/\/+$/, '');
}

/** Validation message for a draft, or `null` when it is acceptable. */
export function validateDraft(draft: ServerDraft): string | null {
  if (!draft.name.trim()) return 'Name is required.';
  const url = normalizeBaseUrl(draft.baseUrl);
  if (!url) return 'Base URL is required.';
  try {
    const parsed = new URL(url);
    if (parsed.protocol !== 'http:' && parsed.protocol !== 'https:') {
      return 'Base URL must use http or https.';
    }
  } catch {
    return 'Base URL is not a valid URL.';
  }
  if (draft.token?.trim() && !canSendToken(url)) return TOKEN_TRANSPORT_MESSAGE;
  return null;
}

function isServerConfig(value: unknown): value is ServerConfig {
  if (!value || typeof value !== 'object') return false;
  const v = value as Record<string, unknown>;
  return (
    typeof v.id === 'string' &&
    typeof v.name === 'string' &&
    typeof v.baseUrl === 'string' &&
    (v.token === undefined || typeof v.token === 'string') &&
    (v.rememberToken === undefined || typeof v.rememberToken === 'boolean') &&
    (v.hasToken === undefined || typeof v.hasToken === 'boolean')
  );
}

/**
 * Reads the stored server list. Entries written by older builds may still carry
 * a plaintext `token`; `serverRepo` migrates those into the token vault.
 */
export function loadServers(store: KeyValueStore | null): ServerConfig[] {
  if (!store) return [];
  try {
    const raw = store.getItem(SERVERS_KEY);
    if (!raw) return [];
    const parsed: unknown = JSON.parse(raw);
    return Array.isArray(parsed) ? parsed.filter(isServerConfig) : [];
  } catch {
    return [];
  }
}

/** Tokens are stripped: only metadata (name, URL, flags) goes to plain storage. */
export function stripToken({ token: _token, ...meta }: ServerConfig): ServerConfig {
  return meta;
}

export function saveServers(store: KeyValueStore | null, servers: ServerConfig[]): boolean {
  if (!store) return false;
  try {
    store.setItem(SERVERS_KEY, JSON.stringify(servers.map(stripToken)));
    return true;
  } catch {
    return false;
  }
}

function fromDraft(id: string, draft: ServerDraft): ServerConfig {
  const token = draft.token?.trim();
  return {
    id,
    name: draft.name.trim(),
    baseUrl: normalizeBaseUrl(draft.baseUrl),
    rememberToken: draft.rememberToken ?? false,
    hasToken: Boolean(token),
    ...(token ? { token } : {}),
  };
}

/** True when a token was configured but is not available in this session. */
export function needsToken(server: ServerConfig): boolean {
  return Boolean(server.hasToken) && !server.token;
}

export function addServer(servers: ServerConfig[], draft: ServerDraft, id = newId()): ServerConfig[] {
  return [...servers, fromDraft(id, draft)];
}

export function updateServer(servers: ServerConfig[], id: string, draft: ServerDraft): ServerConfig[] {
  return servers.map((server) => (server.id === id ? fromDraft(id, draft) : server));
}

export function removeServer(servers: ServerConfig[], id: string): ServerConfig[] {
  return servers.filter((server) => server.id !== id);
}

export function loadSelectedServerId(store: KeyValueStore | null): string | null {
  try {
    return store?.getItem(SELECTED_SERVER_KEY) ?? null;
  } catch {
    return null;
  }
}

export function saveSelectedServerId(store: KeyValueStore | null, id: string | null): void {
  if (!store) return;
  try {
    if (id) store.setItem(SELECTED_SERVER_KEY, id);
    else store.removeItem(SELECTED_SERVER_KEY);
  } catch {
    /* storage unavailable: selection simply is not remembered */
  }
}

export function loadLastModel(store: KeyValueStore | null, serverId: string): string | null {
  try {
    return store?.getItem(LAST_MODEL_PREFIX + serverId) ?? null;
  } catch {
    return null;
  }
}

export function saveLastModel(store: KeyValueStore | null, serverId: string, modelId: string): void {
  try {
    store?.setItem(LAST_MODEL_PREFIX + serverId, modelId);
  } catch {
    /* ignore */
  }
}

/** In-memory store used by tests and as a fallback. */
export function memoryStore(initial: Record<string, string> = {}): KeyValueStore {
  const map = new Map(Object.entries(initial));
  return {
    getItem: (key) => map.get(key) ?? null,
    setItem: (key, value) => void map.set(key, value),
    removeItem: (key) => void map.delete(key),
  };
}
