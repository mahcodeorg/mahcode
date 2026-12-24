// @vitest-environment happy-dom
import { act, createElement } from 'react';
import { createRoot } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { Transport } from '../../api/transport';
import { resetWake } from '../../api/wake';
import { advance, asPhone, FakeDirectSocket, setVisibility, suspendFor } from '../../workspace/wakeReconnect.testutil';
import { TerminalPane } from './TerminalPane';

vi.mock('@xterm/xterm', () => ({
  Terminal: class {
    cols = 80;
    rows = 24;
    options = {};
    loadAddon() {}
    open() {}
    write() {}
    reset() {}
    focus() {}
    dispose() {}
    onData() {
      return { dispose() {} };
    }
    onResize() {
      return { dispose() {} };
    }
    onScroll() {
      return { dispose() {} };
    }
    onWriteParsed() {
      return { dispose() {} };
    }
    buffer = { active: { viewportY: 0, baseY: 0, type: 'normal' } };
  },
}));
vi.mock('@xterm/addon-fit', () => ({ FitAddon: class { fit() {} } }));
vi.mock('@xterm/addon-web-links', () => ({ WebLinksAddon: class {} }));

const transport: Transport = {
  kind: 'direct',
  request: () => Promise.reject(new Error('unused')),
  openSocket: (path) => new FakeDirectSocket(path),
};
let root: ReturnType<typeof createRoot>;
const last = () => FakeDirectSocket.instances.at(-1)!;

beforeEach(async () => {
  (globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
  vi.useFakeTimers();
  vi.spyOn(Math, 'random').mockReturnValue(0.5);
  vi.stubGlobal('ResizeObserver', class { observe() {} disconnect() {} });
  asPhone();
  FakeDirectSocket.reset();
  root = createRoot(document.createElement('div'));
  await act(async () => root.render(createElement(TerminalPane, { terminalId: 't', transport, visible: false })));
  await advance(200);
});
afterEach(() => {
  act(() => root.unmount());
  setVisibility('visible');
  resetWake();
  vi.useRealTimers();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

describe('TerminalPane on wake', () => {
  it('replaces a socket that died during a long suspend', async () => {
    FakeDirectSocket.cutAll();
    suspendFor(120_000);
    await advance(200);
    expect(FakeDirectSocket.instances).toHaveLength(2);
    expect(last().readyState).toBe(1);
  });

  it('keeps an open socket across a brief switch', async () => {
    suspendFor(3_000);
    await advance(10_000);
    expect(FakeDirectSocket.instances).toHaveLength(1);
  });

  it('retries quickly while the network is still coming up', async () => {
    FakeDirectSocket.down = true;
    suspendFor(120_000);
    await advance(2_000);
    FakeDirectSocket.down = false;
    await advance(3_000);
    expect(last().readyState).toBe(1);
  });
});
