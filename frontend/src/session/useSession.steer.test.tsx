// @vitest-environment happy-dom
import { act } from 'react';
import { createRoot } from 'react-dom/client';
import { afterEach, describe, expect, it, vi } from 'vitest';
import type { ApiClient } from '../api/http';
import type { MahcodeSocket } from '../api/ws';
import { useSession, type SessionController } from './useSession';

function makeMocks(sendImpl: (cmd: { command: string }) => boolean) {
  const send = vi.fn(sendImpl);
  const socket = {
    send,
    watch: vi.fn(),
    unwatch: vi.fn(),
    subscribe: vi.fn(),
    unsubscribe: vi.fn(),
    onMessage: vi.fn(() => () => undefined),
    onState: vi.fn(() => () => undefined),
    onResume: vi.fn(() => () => undefined),
    connectionState: 'open',
  } as unknown as MahcodeSocket;
  const api = {
    getSession: vi.fn(async (id: string) => ({ id, status: 'idle' })),
    listMessagesPage: vi.fn(async () => ({ messages: [], hasMore: false })),
    listPendingPermissions: vi.fn(async () => []),
    cancelSession: vi.fn(async () => undefined),
  } as unknown as ApiClient;
  return { api, socket, send };
}

describe('useSession steerQueued & modelRef reset', () => {
  afterEach(() => {
    document.body.innerHTML = '';
  });

  it('keeps queued message when send fails and removes it when send succeeds', async () => {
    let allowSend = true;
    const { api, socket } = makeMocks(() => allowSend);
    let ctrl!: SessionController;
    function Harness({ sessionId }: { sessionId: string }) {
      ctrl = useSession(api, socket, sessionId);
      return null;
    }
    const container = document.createElement('div');
    document.body.appendChild(container);
    const root = createRoot(container);

    await act(async () => {
      root.render(<Harness sessionId="s1" />);
    });

    await act(async () => {
      ctrl.store.dispatch({
        type: 'local_steer',
        steerId: 'q1',
        text: 'hello queued',
      });
      ctrl.store.dispatch({
        type: 'server',
        message: { kind: 'steer_rejected', steer_id: 'q1', reason: 'idle' },
        now: 1000,
      });
    });
    expect(ctrl.store.getState().items.some((i) => i.kind === 'user' && i.key === 'q1' && i.delivery === 'queued')).toBe(true);

    allowSend = false;
    await act(async () => {
      ctrl.steerQueued('q1');
    });
    expect(ctrl.store.getState().items.some((i) => i.kind === 'user' && i.key === 'q1' && i.delivery === 'queued')).toBe(true);

    allowSend = true;
    await act(async () => {
      ctrl.steerQueued('q1');
    });
    expect(ctrl.store.getState().items.some((i) => i.kind === 'user' && i.key === 'q1' && i.delivery === 'queued')).toBe(false);

    await act(async () => {
      root.unmount();
    });
  });

  it('resets modelRef when switching sessions', async () => {
    const sentCommands: Array<{ command: string; session_id?: string; model?: string | null }> = [];
    const { api, socket } = makeMocks((cmd) => {
      sentCommands.push(cmd as { command: string; session_id?: string; model?: string | null });
      return true;
    });
    let ctrl!: SessionController;
    function Harness({ sessionId }: { sessionId: string }) {
      ctrl = useSession(api, socket, sessionId);
      return null;
    }
    const container = document.createElement('div');
    document.body.appendChild(container);
    const root = createRoot(container);

    await act(async () => {
      root.render(<Harness sessionId="s1" />);
    });
    await act(async () => {
      ctrl.send('hi', 'model-from-s1');
    });
    expect(sentCommands.at(-1)?.model).toBe('model-from-s1');

    // Switch to s2 and steer a queued message — model must be null, not leaked from s1.
    await act(async () => {
      root.render(<Harness sessionId="s2" />);
    });
    await act(async () => {
      ctrl.store.dispatch({ type: 'local_steer', steerId: 'q2', text: 'queued in s2' });
      ctrl.store.dispatch({
        type: 'server',
        message: { kind: 'steer_rejected', steer_id: 'q2', reason: 'idle' },
        now: 2000,
      });
    });
    await act(async () => {
      ctrl.steerQueued('q2');
    });
    expect(sentCommands.at(-1)?.model).toBeNull();

    await act(async () => {
      root.unmount();
    });
  });
});
