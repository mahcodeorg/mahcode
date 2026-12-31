// @vitest-environment happy-dom

import { act } from 'react';
import { createRoot } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { ApiError } from '../../api/errors';
import type { ApiClient } from '../../api/http';
import type { MahcodeSocket } from '../../api/ws';
import { toast } from '../ui/Toast';
import { DraftSessionPane } from './DraftSessionPane';

vi.mock('../ui/Toast', () => ({ toast: vi.fn() }));

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const record = { id: 's1', selected_model: null };

async function open(updateSession: ApiClient['updateSession']) {
  const createSession = vi.fn().mockResolvedValue(record);
  const api = { createSession, updateSession } as unknown as ApiClient;
  const send = vi.fn().mockReturnValue(true);
  const onCreated = vi.fn();
  const host = document.body.appendChild(document.createElement('div'));
  const root = createRoot(host);
  await act(async () =>
    root.render(
      <DraftSessionPane
        api={api}
        socket={{ send, reconnectNow: vi.fn() } as unknown as MahcodeSocket}
        server={{ id: 'srv', name: 'Server', url: 'http://localhost', token: '' } as never}
        draft={{ projectId: 'p1', workspaceId: null }}
        label={null}
        projectPath={null}
        models={[]}
        connection="open"
        onOpenMenu={() => undefined}
        onCreated={onCreated}
      />,
    ),
  );
  const box = () => document.querySelector('textarea')!;
  const click = async (selector: string, text: string) => {
    const found = [...document.querySelectorAll<HTMLElement>(selector)].find((el) =>
      (el.getAttribute('aria-label') ?? el.textContent ?? '').startsWith(text),
    )!;
    await act(async () => found.click());
  };
  return {
    createSession,
    send,
    onCreated,
    box,
    pick: async (mode: string) => {
      await click('button', 'Permission mode');
      await click('[role="option"]', mode);
    },
    type: async (text: string) => {
      await act(async () => {
        Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, 'value')!.set!.call(box(), text);
        box().dispatchEvent(new Event('input', { bubbles: true }));
      });
    },
    submit: async () => {
      await act(async () => {
        box().dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true }));
      });
    },
    unmount: () => act(() => root.unmount()),
  };
}

beforeEach(() => {
  globalThis.localStorage?.clear();
  vi.mocked(toast).mockClear();
});

afterEach(() => {
  document.body.innerHTML = '';
});

describe('a new session whose permission mode cannot be set', () => {
  it('sends nothing, then retries on the same session', async () => {
    const updateSession = vi
      .fn()
      .mockRejectedValueOnce(new Error('boom'))
      .mockRejectedValueOnce(new Error('boom'))
      .mockResolvedValue(record);
    const pane = await open(updateSession);
    await pane.pick('Ask for approval');
    await pane.type('hello');

    for (const attempt of [1, 2]) {
      await pane.submit();
      expect(updateSession).toHaveBeenCalledTimes(attempt);
      expect(pane.send).not.toHaveBeenCalled();
      expect(pane.onCreated).not.toHaveBeenCalled();
      expect(pane.box().value).toBe('hello');
    }
    expect(toast).toHaveBeenLastCalledWith(
      'Could not set the permission mode to "Ask for approval", so the message was not sent: boom',
      'error',
      8000,
    );

    await pane.submit();
    expect(pane.createSession).toHaveBeenCalledTimes(1);
    expect(updateSession).toHaveBeenLastCalledWith('s1', { permission_mode: 'ask' });
    expect(pane.send).toHaveBeenCalledTimes(1);
    expect(pane.send).toHaveBeenCalledWith(expect.objectContaining({ session_id: 's1', content: 'hello' }));
    expect(pane.onCreated).toHaveBeenCalledTimes(1);
    pane.unmount();
  });

  it('resets the session when the default is picked instead', async () => {
    const updateSession = vi.fn().mockRejectedValueOnce(new Error('boom')).mockResolvedValue(record);
    const pane = await open(updateSession);
    await pane.pick('Ask for approval');
    await pane.type('hello');
    await pane.submit();
    await pane.pick('Default');
    await pane.submit();
    expect(pane.createSession).toHaveBeenCalledTimes(1);
    expect(updateSession).toHaveBeenLastCalledWith('s1', { permission_mode: null });
    expect(pane.send).toHaveBeenCalledTimes(1);
    pane.unmount();
  });

  it('creates a new session when the kept one is gone', async () => {
    const updateSession = vi
      .fn()
      .mockRejectedValueOnce(new Error('boom'))
      .mockRejectedValueOnce(new ApiError('session not found', 404))
      .mockResolvedValue({ ...record, id: 's2' });
    const pane = await open(updateSession);
    pane.createSession.mockResolvedValueOnce(record).mockResolvedValue({ ...record, id: 's2' });
    await pane.pick('Ask for approval');
    await pane.type('hello');

    await pane.submit();
    await pane.submit();
    expect(pane.createSession).toHaveBeenCalledTimes(1);
    expect(pane.send).not.toHaveBeenCalled();
    expect(toast).toHaveBeenLastCalledWith(
      'Could not set the permission mode to "Ask for approval", so the message was not sent: session not found',
      'error',
      8000,
    );

    await pane.submit();
    expect(pane.createSession).toHaveBeenCalledTimes(2);
    expect(updateSession).toHaveBeenLastCalledWith('s2', { permission_mode: 'ask' });
    expect(pane.send).toHaveBeenCalledTimes(1);
    expect(pane.send).toHaveBeenCalledWith(expect.objectContaining({ session_id: 's2' }));
    pane.unmount();
  });

  it('makes no permission request when none was picked', async () => {
    const updateSession = vi.fn();
    const pane = await open(updateSession);
    await pane.type('hello');
    await pane.submit();
    expect(updateSession).not.toHaveBeenCalled();
    expect(pane.send).toHaveBeenCalledTimes(1);
    pane.unmount();
  });
});
