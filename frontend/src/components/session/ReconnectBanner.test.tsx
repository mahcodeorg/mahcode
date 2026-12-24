// @vitest-environment happy-dom
import { act, createElement } from 'react';
import { createRoot } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { ConnectionState } from '../../api/ws';
import { BANNER_DELAY_MS, ReconnectBanner } from './ReconnectBanner';

const host = document.createElement('div');
let root: ReturnType<typeof createRoot>;
const retry = vi.fn();
const show = (connection: ConnectionState) =>
  act(() => root.render(createElement(ReconnectBanner, { connection, onRetry: retry })));
const wait = (ms: number) => act(() => vi.advanceTimersByTimeAsync(ms));

beforeEach(() => {
  (globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
  vi.useFakeTimers();
  root = createRoot(host);
});
afterEach(() => {
  act(() => root.unmount());
  vi.useRealTimers();
});

describe('ReconnectBanner', () => {
  it('stays hidden for a short reconnect', async () => {
    await show('closed');
    await wait(BANNER_DELAY_MS - 100);
    await show('open');
    await wait(BANNER_DELAY_MS);
    expect(host.textContent).toBe('');
    // The next drop gets the full delay again.
    await show('closed');
    expect(host.textContent).toBe('');
  });

  it('appears when the socket stays down and offers a retry', async () => {
    await show('closed');
    await wait(500);
    await show('connecting');
    await wait(600);
    expect(host.textContent).toContain('Connecting to live updates');
    act(() => host.querySelector('button')!.click());
    expect(retry).toHaveBeenCalled();
  });
});
