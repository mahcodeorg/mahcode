// @vitest-environment happy-dom
// A question or permission request on a visible, focused page is reported as seen.
import { act } from 'react';
import { createRoot } from 'react-dom/client';
import { afterEach, describe, expect, it, vi } from 'vitest';
import type { ApiClient } from '../../api/http';
import type { MahcodeSocket } from '../../api/ws';
import { PromptSeenContext } from '../../session/promptSeen';
import { memoryStore } from '../../store/servers';
import { SessionPane } from './SessionPane';

Object.assign(globalThis, { IS_REACT_ACT_ENVIRONMENT: true });

const never = () => new Promise<never>(() => undefined);
const api = new Proxy(
  {
    listMessagesPage: async () => ({ messages: [], has_more: false, next_cursor: null }),
    getSession: async () => ({ id: 's1', status: 'idle' }),
  } as Record<string, unknown>,
  { get: (target, key: string) => target[key] ?? never },
) as unknown as ApiClient;

afterEach(() => {
  document.body.innerHTML = '';
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

describe('a prompt in the open session', () => {
  it('is reported when the page has focus, not before', async () => {
    Object.defineProperty(window, 'localStorage', { configurable: true, value: memoryStore() });
    vi.stubGlobal('fetch', () => new Promise<never>(() => undefined));
    const listeners = new Set<(message: unknown) => void>();
    const socket = new Proxy(
      {
        connectionState: 'open',
        onMessage: (listener: (message: unknown) => void) => {
          listeners.add(listener);
          return () => listeners.delete(listener);
        },
      } as Record<string, unknown>,
      { get: (target, key: string) => target[key] ?? (() => () => undefined) },
    ) as unknown as MahcodeSocket;
    const focused = vi.spyOn(document, 'hasFocus').mockReturnValue(false);
    const seen = vi.fn();
    const root = createRoot(document.body.appendChild(document.createElement('div')));
    await act(async () =>
      root.render(
        <PromptSeenContext.Provider value={seen}>
          <SessionPane
            api={api}
            socket={socket}
            server={{ id: 'srv', name: 'Local', baseUrl: 'http://127.0.0.1:1' }}
            sessionId="s1"
            record={null}
            models={[]}
            connection="open"
            onOpenMenu={() => undefined}
            onSessionChanged={() => undefined}
          />
        </PromptSeenContext.Provider>,
      ),
    );
    await act(async () => {
      for (const listener of listeners) listener({ kind: 'subscribed', session_id: 's1' });
      await new Promise((resolve) => setTimeout(resolve, 20));
      for (const listener of listeners) {
        listener({
          kind: 'permission_requested',
          request_id: 'r1',
          session_id: 's1',
          prompt_session_id: 's1',
          message_id: 'm',
          call_id: 'c',
          tool_name: 'shell',
          canonical_target: 'ls',
          suggested_directory: '/',
          capability: 'execute',
        });
      }
      await new Promise((resolve) => setTimeout(resolve, 80));
    });
    expect(document.body.textContent).toContain('ls');
    expect(seen).not.toHaveBeenCalled();
    focused.mockReturnValue(true);
    act(() => void window.dispatchEvent(new Event('focus')));
    expect(seen).toHaveBeenCalledWith('s1', 'r1');
    act(() => root.unmount());
  });
});
