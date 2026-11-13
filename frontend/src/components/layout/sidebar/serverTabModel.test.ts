import { describe, expect, it } from 'vitest';
import type { AuthState } from '../../../store/authState';
import type { ServerConfig } from '../../../store/servers';
import { buildServerTabs, overflowFades, serverShortcutIndex, shortcutLabel, tabStatus } from './serverTabModel';

const OK: AuthState = { kind: 'ok' };
const direct = (id: string, name = id, extra: Partial<ServerConfig> = {}): ServerConfig => ({ id, name, baseUrl: `http://${id}:4040`, ...extra });
const relay = (id: string): ServerConfig => ({
  id,
  name: `${id} (via relay)`,
  baseUrl: `wss://relay/v1/connect/${id}`,
  kind: 'relay',
  relay: { relayUrl: 'wss://relay', machineId: id, daemonKey: 'k', deviceId: 'd' },
  relaySecrets: { clientToken: 't', devicePrivateKey: 'p' },
  hasToken: true,
});

describe('tabStatus', () => {
  it('maps the active socket state', () => {
    expect(tabStatus({ active: true, auth: OK, connection: 'open' })).toBe('connected');
    expect(tabStatus({ active: true, auth: OK, connection: 'connecting' })).toBe('connecting');
    expect(tabStatus({ active: true, auth: OK, connection: 'closed' })).toBe('connecting');
  });

  it('auth problems are always red', () => {
    expect(tabStatus({ active: true, auth: { kind: 'token_rejected' }, connection: 'open' })).toBe('error');
    expect(tabStatus({ active: false, auth: { kind: 'throttled', until: 1 }, probe: 'ok' })).toBe('error');
  });

  it('maps background probes and defaults to grey', () => {
    expect(tabStatus({ active: false, auth: OK, probe: 'ok' })).toBe('connected');
    expect(tabStatus({ active: false, auth: OK, probe: 'unreachable' })).toBe('error');
    expect(tabStatus({ active: false, auth: OK, probe: 'rejected' })).toBe('error');
    expect(tabStatus({ active: false, auth: OK })).toBe('idle');
    expect(tabStatus({ active: false, auth: OK, probe: 'ok', missingCredentials: true })).toBe('idle');
  });
});

describe('buildServerTabs', () => {
  const build = (servers: ServerConfig[], activeId: string, auth: Record<string, AuthState> = {}) =>
    buildServerTabs({ servers, activeId, connection: 'open', authOf: (id) => auth[id] ?? OK, probes: { b: 'ok' }, mac: true });

  it('keeps the configured order and marks the active tab', () => {
    const tabs = build([direct('a', 'Main'), direct('b', 'Oracle'), relay('c')], 'b');
    expect(tabs.map((t) => t.id)).toEqual(['a', 'b', 'c']);
    expect(tabs.map((t) => t.active)).toEqual([false, true, false]);
    expect(tabs.map((t) => t.status)).toEqual(['idle', 'connected', 'idle']);
    expect(tabs[2]!.relay).toBe(true);
    expect(tabs[2]!.name).toBe('c');
    expect(tabs[2]!.title).toBe('c — ⌘3 · status unknown · via relay');
  });

  it('numbers the first nine tabs and puts the shortcut in the tooltip', () => {
    const servers = Array.from({ length: 11 }, (_, i) => direct(`s${i}`, `S${i}`));
    const tabs = build(servers, 's0');
    expect(tabs.map((t) => t.shortcut)).toEqual([1, 2, 3, 4, 5, 6, 7, 8, 9, null, null]);
    expect(tabs[0]!.title).toBe('S0 — ⌘1 · connected');
    expect(tabs[10]!.title).toBe('S10 · status unknown');
  });

  it('names auth problems in the tooltip', () => {
    const tabs = build([direct('a', 'Main'), direct('b', 'Oracle')], 'a', { b: { kind: 'token_rejected' } });
    expect(tabs[1]!.status).toBe('error');
    expect(tabs[1]!.title).toBe('Oracle — ⌘2 · token rejected');
  });

  it('greys out servers whose token is not on this device', () => {
    const tabs = build([direct('a'), direct('b', 'b', { hasToken: true })], 'a');
    expect(tabs[1]!.status).toBe('idle');
  });
});

describe('serverShortcutIndex', () => {
  const key = (over: Partial<KeyboardEvent> & { code?: string }) => ({ key: '1', metaKey: false, ctrlKey: false, altKey: false, shiftKey: false, ...over });

  it('uses Cmd on macOS and Ctrl elsewhere', () => {
    expect(serverShortcutIndex(key({ metaKey: true, key: '1' }), true)).toBe(0);
    expect(serverShortcutIndex(key({ ctrlKey: true, key: '9' }), false)).toBe(8);
    expect(serverShortcutIndex(key({ ctrlKey: true, key: '1' }), true)).toBeNull();
    expect(serverShortcutIndex(key({ metaKey: true, key: '1' }), false)).toBeNull();
  });

  it('ignores 0, letters, and Alt/Shift/both-modifier combos', () => {
    expect(serverShortcutIndex(key({ metaKey: true, key: '0' }), true)).toBeNull();
    expect(serverShortcutIndex(key({ metaKey: true, key: 'i' }), true)).toBeNull();
    expect(serverShortcutIndex(key({ metaKey: true, shiftKey: true, key: '!' , code: 'Digit1' }), true)).toBeNull();
    expect(serverShortcutIndex(key({ metaKey: true, altKey: true }), true)).toBeNull();
    expect(serverShortcutIndex(key({ metaKey: true, ctrlKey: true }), true)).toBeNull();
    expect(serverShortcutIndex(key({}), true)).toBeNull();
  });

  it('reads the physical digit when the layout produces another character', () => {
    expect(serverShortcutIndex(key({ metaKey: true, key: '&', code: 'Digit1' }), true)).toBe(0);
  });

  it('formats platform labels', () => {
    expect(shortcutLabel(2, true)).toBe('⌘2');
    expect(shortcutLabel(2, false)).toBe('Ctrl+2');
  });
});

describe('overflowFades', () => {
  it('shows no fades when everything fits', () => {
    expect(overflowFades(0, 200, 200)).toEqual({ left: false, right: false });
  });
  it('fades the side that has hidden tabs', () => {
    expect(overflowFades(0, 400, 200)).toEqual({ left: false, right: true });
    expect(overflowFades(100, 400, 200)).toEqual({ left: true, right: true });
    expect(overflowFades(200, 400, 200)).toEqual({ left: true, right: false });
  });
});
