import { describe, expect, it, vi } from 'vitest';
import type { KeyValueStore } from '../store/servers';
import { lastSessionFor } from '../store/lastSession';
import { SESSION_A } from '../testutil/hostFixtures';
import { consumeEditRequest, openSessionOnHost, openWorkspaceOnHost, requestEditOnMount } from './hostNavigation';

function memoryStore(): KeyValueStore {
  const map = new Map<string, string>();
  return { getItem: (k) => map.get(k) ?? null, setItem: (k, v) => void map.set(k, v), removeItem: (k) => void map.delete(k) };
}

describe('hostNavigation', () => {
  it('a session on another host switches the host after remembering the session', () => {
    const store = memoryStore();
    const order: string[] = [];
    const switchHost = vi.fn((id: string) => order.push(`switch:${id}:${lastSessionFor(store, id)}`));
    const select = vi.fn();
    openSessionOnHost({ activeHostId: 'a', store, switchHost, select }, 'b', 'w', SESSION_A);
    expect(order).toEqual([`switch:b:${SESSION_A}`]);
    expect(select).not.toHaveBeenCalled();
  });

  it('a session on the active host just selects', () => {
    const switchHost = vi.fn();
    const select = vi.fn();
    openSessionOnHost({ activeHostId: 'a', store: memoryStore(), switchHost, select }, 'a', 'w', SESSION_A);
    expect(select).toHaveBeenCalledWith('w', SESSION_A);
    expect(switchHost).not.toHaveBeenCalled();
  });

  it('a workspace on another host switches; on the active host opens it', () => {
    const switchHost = vi.fn();
    const open = vi.fn();
    const deps = { activeHostId: 'a', store: memoryStore(), switchHost, select: vi.fn() };
    openWorkspaceOnHost(deps, 'b', 'w', SESSION_A, open);
    expect(switchHost).toHaveBeenCalledWith('b');
    openWorkspaceOnHost(deps, 'a', 'w', null, open);
    expect(open).toHaveBeenCalledWith('w');
  });

  it('edit requests are consumed once by the matching host', () => {
    requestEditOnMount('b');
    expect(consumeEditRequest('a')).toBe(false);
    expect(consumeEditRequest('b')).toBe(true);
    expect(consumeEditRequest('b')).toBe(false);
  });
});
