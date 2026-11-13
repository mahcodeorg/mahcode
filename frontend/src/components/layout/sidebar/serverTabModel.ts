// Pure model for the desktop server tab strip at the top of the sidebar:
// tab order, status-dot mapping, keyboard shortcuts and overflow fades.

import type { ConnectionState } from '../../../api/ws';
import type { AuthState } from '../../../store/authState';
import { isRelayServer, needsToken, type ServerConfig } from '../../../store/servers';

/** Dot colour: green / amber / red / grey. */
export type TabStatus = 'connected' | 'connecting' | 'error' | 'idle';

/** Result of the last background health probe of a non-active server. */
export type ProbeResult = 'ok' | 'unreachable' | 'rejected';

export interface ServerTab {
  id: string;
  name: string;
  relay: boolean;
  active: boolean;
  status: TabStatus;
  /** 1-based position used by Cmd/Ctrl+N, or null past the ninth tab. */
  shortcut: number | null;
  /** Native tooltip, e.g. "Main — ⌘1 · connected". */
  title: string;
}

/** Maximum number of tabs reachable with Cmd/Ctrl+digit. */
export const MAX_SHORTCUT = 9;

/**
 * Status of one server. An auth problem always wins (red): a rejected token or
 * a daemon-side throttle means we must not talk to that server right now.
 */
export function tabStatus(input: {
  active: boolean;
  auth: AuthState;
  /** Live socket state; only meaningful for the active server. */
  connection?: ConnectionState;
  probe?: ProbeResult;
  /** No token / pairing data on this device: nothing to show. */
  missingCredentials?: boolean;
}): TabStatus {
  if (input.auth.kind !== 'ok') return 'error';
  if (input.active) {
    if (input.connection === 'open') return 'connected';
    // `closed` on the open server means the socket is between retries.
    return 'connecting';
  }
  if (input.missingCredentials) return 'idle';
  if (input.probe === 'ok') return 'connected';
  if (input.probe === 'unreachable' || input.probe === 'rejected') return 'error';
  return 'idle';
}

export const STATUS_TEXT: Record<TabStatus, string> = {
  connected: 'connected',
  connecting: 'connecting',
  error: 'unreachable',
  idle: 'status unknown',
};

/** "⌘1" on Apple platforms, "Ctrl+1" elsewhere. */
export function shortcutLabel(index: number, mac: boolean): string {
  return mac ? `⌘${index}` : `Ctrl+${index}`;
}

export function isApplePlatform(): boolean {
  try {
    const nav = typeof navigator === 'undefined' ? null : navigator;
    return !!nav && /mac|iphone|ipad/i.test(nav.platform || nav.userAgent);
  } catch {
    return false;
  }
}

/** Tab label: the relay glyph replaces the "(via relay)" suffix pairing adds. */
export function tabLabel(name: string): string {
  return name.replace(/\s*\(via relay\)$/i, '') || name;
}

/** Tabs in the configured server order (the order of the server list). */
export function buildServerTabs(input: {
  servers: readonly ServerConfig[];
  activeId: string;
  connection: ConnectionState;
  authOf: (id: string) => AuthState;
  probes: Readonly<Record<string, ProbeResult | undefined>>;
  mac: boolean;
}): ServerTab[] {
  return input.servers.map((server, index) => {
    const active = server.id === input.activeId;
    const status = tabStatus({
      active,
      auth: input.authOf(server.id),
      connection: active ? input.connection : undefined,
      probe: input.probes[server.id],
      missingCredentials: needsToken(server),
    });
    const shortcut = index < MAX_SHORTCUT ? index + 1 : null;
    const auth = input.authOf(server.id);
    const statusText = auth.kind === 'token_rejected' ? 'token rejected' : auth.kind === 'throttled' ? 'locked out' : STATUS_TEXT[status];
    const label = tabLabel(server.name);
    const parts = [shortcut ? `${label} — ${shortcutLabel(shortcut, input.mac)}` : label, statusText];
    if (isRelayServer(server)) parts.push('via relay');
    return { id: server.id, name: tabLabel(server.name), relay: isRelayServer(server), active, status, shortcut, title: parts.join(' · ') };
  });
}

/**
 * Server index (0-based) selected by a keydown, or null. Cmd+digit on macOS,
 * Ctrl+digit elsewhere; Alt/Shift combos and the other modifier are ignored so
 * we never shadow editor shortcuts.
 */
export function serverShortcutIndex(
  event: Pick<KeyboardEvent, 'key' | 'metaKey' | 'ctrlKey' | 'altKey' | 'shiftKey'> & { code?: string },
  mac: boolean,
): number | null {
  if (event.altKey || event.shiftKey) return null;
  const primary = mac ? event.metaKey && !event.ctrlKey : event.ctrlKey && !event.metaKey;
  if (!primary) return null;
  const digit = /^Digit([1-9])$/.exec(event.code ?? '')?.[1] ?? (/^[1-9]$/.test(event.key) ? event.key : null);
  return digit ? Number(digit) - 1 : null;
}

/** Fade edges of the horizontally scrolling strip. */
export function overflowFades(scrollLeft: number, scrollWidth: number, clientWidth: number): { left: boolean; right: boolean } {
  const overflow = scrollWidth - clientWidth > 1;
  if (!overflow) return { left: false, right: false };
  return { left: scrollLeft > 1, right: scrollLeft + clientWidth < scrollWidth - 1 };
}
