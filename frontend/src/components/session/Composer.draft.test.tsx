// @vitest-environment happy-dom

import { act } from 'react';
import { createRoot } from 'react-dom/client';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { Composer } from './Composer';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const KEY = 'mahcode.draft.s.new.w';

/** Sends the stored draft; the chat that opens replaces the composer first. */
async function send(delivered: boolean) {
  localStorage.setItem(KEY, 'hello there');
  const root = createRoot(document.body.appendChild(document.createElement('div')));
  const onSend = async () => {
    await Promise.resolve();
    if (delivered) root.unmount();
    return delivered;
  };
  await act(async () => root.render(<Composer draftKey={KEY} running={false} onSend={onSend} onStop={() => undefined} />));
  await act(async () => document.querySelector<HTMLButtonElement>('button[aria-label="Send"]')!.click());
  await act(async () => new Promise((resolve) => setTimeout(resolve, 0)));
}

describe('the stored draft of a new chat', () => {
  beforeEach(() => {
    const data = new Map<string, string>();
    const store = {
      getItem: (key: string) => data.get(key) ?? null,
      setItem: (key: string, value: string) => void data.set(key, value),
      removeItem: (key: string) => void data.delete(key),
    };
    vi.stubGlobal('localStorage', store);
    vi.stubGlobal('sessionStorage', { getItem: () => null, setItem: () => undefined, removeItem: () => undefined });
    document.body.innerHTML = '';
  });

  it('is cleared once the message is sent', async () => {
    await send(true);
    expect(localStorage.getItem(KEY)).toBeNull();
  });

  it('stays when sending fails', async () => {
    await send(false);
    expect(localStorage.getItem(KEY)).toBe('hello there');
  });
});
