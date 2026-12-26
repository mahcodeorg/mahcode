// @vitest-environment happy-dom
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { probeLocal, type Probe } from '../lib/localDaemon';
import { useLocalDaemon } from './useLocalDaemon';

vi.mock('../lib/localDaemon', async (original) => ({
  ...(await original<typeof import('../lib/localDaemon')>()),
  probeLocal: vi.fn(),
}));

Object.assign(globalThis, { IS_REACT_ACT_ENVIRONMENT: true });

const probe = vi.mocked(probeLocal);
const found = vi.fn();
let root: Root;
let hidden = false;

function Harness() {
  useLocalDaemon(true, found);
  return null;
}

const wait = (ms: number) => act(() => vi.advanceTimersByTimeAsync(ms));
const setHidden = (value: boolean) =>
  act(async () => {
    hidden = value;
    document.dispatchEvent(new Event('visibilitychange'));
  });

describe('useLocalDaemon', () => {
  beforeEach(async () => {
    vi.useFakeTimers();
    hidden = false;
    Object.defineProperty(document, 'hidden', { configurable: true, get: () => hidden });
    probe.mockReset().mockResolvedValue({ kind: 'absent' });
    found.mockReset();
    root = createRoot(document.createElement('div'));
    await act(async () => root.render(<Harness />));
  });
  afterEach(() => {
    act(() => root.unmount());
    vi.useRealTimers();
  });

  it('keeps looking, ever less often, and stops once found', async () => {
    await wait(0);
    expect(probe).toHaveBeenCalledTimes(1);
    await wait(2000);
    expect(probe).toHaveBeenCalledTimes(2);
    await wait(2000);
    expect(probe).toHaveBeenCalledTimes(2);
    const ok: Probe = { kind: 'ok', baseUrl: 'http://127.0.0.1:4040', version: '1' };
    probe.mockResolvedValue(ok);
    await wait(1000);
    expect(found).toHaveBeenCalledWith(ok);
    await wait(60_000);
    expect(probe).toHaveBeenCalledTimes(3);
  });

  it('does nothing while the page is hidden and checks at once when shown', async () => {
    await wait(0);
    await setHidden(true);
    await wait(60_000);
    expect(probe).toHaveBeenCalledTimes(1);
    await setHidden(false);
    expect(probe).toHaveBeenCalledTimes(2);
  });
});
