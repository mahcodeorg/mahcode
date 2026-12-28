// @vitest-environment happy-dom
import { act, useRef } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { BotView } from '../../api/bots';
import type { ApiClient } from '../../api/http';
import type { ServerMessage } from '../../api/types';
import type { MahcodeSocket } from '../../api/ws';
import { loadPrefs } from './placement';
import { TOUCH_HOLD_MS } from './useCharacterPointer';
import { useCharacter3d, type Character3dOptions } from './useCharacter3d';
import { fetchAnimation, forgetModels } from './useCharacterViewer';

const viewers: Array<Record<string, ReturnType<typeof vi.fn>>> = [];
let loaded = 0;
let webgl = true;
vi.mock('./viewer/viewer', () => {
  loaded += 1;
  return {
    createViewer: () => {
      if (!webgl) throw new Error('no WebGL');
      const viewer = Object.fromEntries(
        ['setMood', 'setTalking', 'setHeld', 'stopAnimation', 'click', 'lookAt', 'resize', 'setActive', 'dispose'].map(
          (n) => [n, vi.fn()],
        ),
      );
      viewer.load = vi.fn(async () => undefined);
      viewer.playAnimation = vi.fn(async () => undefined);
      viewer.readAlpha = vi.fn(() => null);
      viewers.push(viewer);
      return viewer;
    },
  };
});

const bot = (id: string, icon = '3d:miku', kind: 'personal' | 'project' = 'personal') =>
  ({ id, icon, kind, attention: null, unread: false }) as unknown as BotView;

const getCharacterModel = vi.fn(async (_id: string) => new ArrayBuffer(8));
const getCharacterAnimation = vi.fn(async (_clip: string) => new ArrayBuffer(12));
const api = { getCharacterModel, getCharacterAnimation } as unknown as ApiClient;

function makeSocket() {
  const listeners = new Set<(message: ServerMessage) => void>();
  return {
    socket: {
      onMessage: (fn: (message: ServerMessage) => void) => {
        listeners.add(fn);
        return () => listeners.delete(fn);
      },
    } as unknown as MahcodeSocket,
    emit: (message: ServerMessage) => {
      listeners.forEach((fn) => fn(message));
    },
  };
}

function Chat(props: Partial<Character3dOptions>) {
  const transcriptRef = useRef<HTMLDivElement>(null);
  const { layer } = useCharacter3d({
    api, serverId: 's', bot: bot('b1'), running: false, compacting: false, asking: false,
    waitingOn: 0, inset: 0, transcriptRef, ...props,
  });
  return (
    <div>
      <div ref={transcriptRef} data-transcript />
      {layer}
    </div>
  );
}

let root: Root;
let host: HTMLDivElement;
const size = { width: 1200, height: 800 };

beforeEach(() => {
  (globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
  Object.defineProperty(HTMLElement.prototype, 'clientWidth', { configurable: true, get: () => size.width });
  Object.defineProperty(HTMLElement.prototype, 'clientHeight', { configurable: true, get: () => size.height });
  Object.defineProperty(HTMLElement.prototype, 'offsetHeight', { configurable: true, get: () => size.height - 100 });
  size.width = 1200;
  const items = new Map<string, string>();
  Object.defineProperty(globalThis, 'localStorage', {
    configurable: true,
    value: {
      getItem: (key: string) => items.get(key) ?? null,
      setItem: (key: string, value: string) => void items.set(key, value),
    },
  });
  forgetModels();
  getCharacterModel.mockClear();
  getCharacterModel.mockResolvedValue(new ArrayBuffer(8));
  getCharacterAnimation.mockClear();
  getCharacterAnimation.mockResolvedValue(new ArrayBuffer(12));
  viewers.length = 0;
  webgl = true;
  host = document.body.appendChild(document.createElement('div'));
  root = createRoot(host);
});

afterEach(async () => {
  await act(async () => root.unmount());
  host.remove();
  vi.useRealTimers();
});

async function show(ui: React.ReactNode) {
  await act(async () => root.render(ui));
  for (let i = 0; i < 5; i += 1) await act(async () => new Promise((r) => setTimeout(r, 0)));
}
const figure = () => host.querySelector<HTMLDivElement>('[data-testid=character-3d]');
const hit = () => host.querySelector<HTMLDivElement>('[data-testid=character-3d-hit]')!;
const pointer = (type: string, x: number, y: number) =>
  act(async () => {
    hit().dispatchEvent(new PointerEvent(type, { bubbles: true, button: 0, pointerId: 1, clientX: x, clientY: y }));
  });
const drag = async (dx: number, dy: number) => {
  await pointer('pointerdown', 500, 500);
  await pointer('pointermove', 500 + dx, 500 + dy);
  await pointer('pointerup', 500 + dx, 500 + dy);
};
const spotOf = () => [figure()!.style.right, figure()!.style.bottom];
const press = async (label: string) => {
  await act(async () => {
    host.querySelector<HTMLButtonElement>(`[aria-label="${label}"]`)!.click();
  });
};

describe('useCharacter3d', () => {
  it('loads nothing 3D for project bots, 2D avatars or phones', async () => {
    await show(<Chat bot={bot('p', '3d:miku', 'project')} />);
    await show(<Chat bot={bot('q', 'avatar:203')} />);
    await show(<Chat bot={null} />);
    const match = window.matchMedia;
    window.matchMedia = ((q: string) => ({
      matches: false, media: q, addEventListener: () => undefined, removeEventListener: () => undefined,
    })) as unknown as typeof window.matchMedia;
    await show(<Chat key="phone" />);
    window.matchMedia = match;
    expect(host.querySelector('[data-testid=character-3d-layer]')).toBeNull();
    expect(getCharacterModel).not.toHaveBeenCalled();
    expect(loaded).toBe(0);
  });

  it('shows the character, and frees it when the chat changes', async () => {
    await show(<Chat />);
    expect(figure()!.dataset.characterStatus).toBe('live');
    expect(getCharacterModel).toHaveBeenCalledWith('miku');
    await show(<Chat bot={bot('b2')} />);
    expect(viewers).toHaveLength(2);
    expect(viewers[0]!.dispose).toHaveBeenCalled();
    await show(<Chat bot={bot('q', 'avatar:203')} />);
    expect(viewers[1]!.dispose).toHaveBeenCalled();
    // The model itself is downloaded once.
    expect(getCharacterModel).toHaveBeenCalledTimes(1);
  });

  it('draws only one character when two chats are open', async () => {
    await show(
      <>
        <Chat />
        <Chat bot={bot('b2')} />
      </>,
    );
    expect(host.querySelectorAll('[data-testid=character-3d]')).toHaveLength(1);
  });

  it('is dragged, stays there after a reload, and goes back on double-click', async () => {
    await show(<Chat />);
    const home = spotOf();
    await drag(-300, -200);
    expect(spotOf()).not.toEqual(home);
    const dropped = spotOf();
    expect(viewers[0]!.setHeld!.mock.calls).toEqual([[true], [false]]);
    expect(viewers[0]!.click).not.toHaveBeenCalled();

    await act(async () => root.unmount());
    root = createRoot(host);
    await show(<Chat />);
    expect(spotOf()).toEqual(dropped);
    // Another bot keeps its own place.
    await show(<Chat bot={bot('b2')} />);
    expect(spotOf()).toEqual(home);
    await show(<Chat />);

    await act(async () => {
      hit().dispatchEvent(new MouseEvent('dblclick', { bubbles: true }));
    });
    expect(spotOf()).toEqual(home);
    expect(loadPrefs('s', 'b1').spot).toBeNull();
  });

  it('cannot be dragged out of sight', async () => {
    await show(<Chat />);
    await drag(5000, 5000);
    expect(spotOf()).toEqual(['0px', '0px']);
    await drag(-5000, -5000);
    expect(spotOf()).toEqual(['1002px', '500px']);
  });

  it('treats a press without movement as a click', async () => {
    await show(<Chat />);
    await pointer('pointerdown', 10, 10);
    await pointer('pointerup', 11, 10);
    expect(viewers[0]!.click).toHaveBeenCalled();
    expect(loadPrefs('s', 'b1').spot).toBeNull();
  });

  it('takes no pointer events, so scrolling over it stays native', async () => {
    await show(<Chat />);
    expect(hit().className).toContain('pointer-events-none');
    expect(hit().className).not.toContain('touch-none');
  });

  it('lets a finger swipe scroll, and drags only after a hold', async () => {
    await show(<Chat />);
    vi.useFakeTimers();
    const touch = (type: string, x: number) =>
      act(async () => {
        hit().dispatchEvent(new PointerEvent(type, { bubbles: true, button: 0, pointerId: 2, pointerType: 'touch', clientX: x, clientY: 500 }));
      });
    const home = spotOf();
    await touch('pointerdown', 500);
    await touch('pointermove', 300);
    await touch('pointerup', 300);
    expect(spotOf()).toEqual(home);
    expect(viewers[0]!.click).not.toHaveBeenCalled();

    await touch('pointerdown', 500);
    await act(async () => vi.advanceTimersByTimeAsync(TOUCH_HOLD_MS));
    await touch('pointermove', 300);
    await touch('pointerup', 300);
    expect(spotOf()).not.toEqual(home);
  });

  it('keeps a press on it from clicking what is underneath', async () => {
    await show(<Chat />);
    const under = vi.fn();
    host.addEventListener('click', under);
    await pointer('pointerdown', 10, 10);
    await pointer('pointerup', 10, 10);
    await act(async () => {
      hit().click();
    });
    expect(under).not.toHaveBeenCalled();
    // The next click elsewhere is not swallowed.
    await act(async () => {
      host.querySelector<HTMLElement>('[data-transcript]')!.dispatchEvent(new PointerEvent('pointerdown', { bubbles: true, button: 0 }));
      host.querySelector<HTMLElement>('[data-transcript]')!.click();
    });
    expect(under).toHaveBeenCalledTimes(1);
  });

  it('can be resized, hidden and brought back', async () => {
    // Wide enough for the large size to stand beside the column unshrunk.
    size.width = 1500;
    await show(<Chat />);
    await act(async () => hit().focus());
    await press('Large size');
    expect(figure()!.style.height).toBe('400px');
    await press('About Miku');
    expect(host.textContent).toContain('by Zero');
    await press('Hide Miku');
    expect(figure()).toBeNull();
    expect(viewers[0]!.dispose).toHaveBeenCalled();
    expect(loadPrefs('s', 'b1')).toMatchObject({ hidden: true, size: 'large' });
    await press('Show Miku');
    await show(<Chat />);
    expect(figure()!.style.height).toBe('400px');
  });

  it('follows the bot: thinking, asking, sleepy, and happy after a reply', async () => {
    const mood = () => figure()!.dataset.characterMood;
    await show(<Chat running />);
    expect(mood()).toBe('thinking');
    await show(<Chat running asking />);
    expect(mood()).toBe('question');
    await show(<Chat compacting />);
    expect(mood()).toBe('sleepy');
    await show(<Chat running />);
    await show(<Chat />);
    expect(mood()).toBe('happy');
    expect(viewers[0]!.setMood).toHaveBeenLastCalledWith('happy');
  });

  it('keeps the picture while the download fails and retries quietly', async () => {
    vi.useFakeTimers();
    getCharacterModel.mockRejectedValueOnce(new Error('offline'));
    await act(async () => root.render(<Chat />));
    await act(async () => vi.advanceTimersByTimeAsync(100));
    expect(figure()!.dataset.characterStatus).toBe('failed');
    expect(figure()!.querySelector('.bot-avatar-sprite')).not.toBeNull();
    await act(async () => vi.advanceTimersByTimeAsync(5000));
    expect(getCharacterModel).toHaveBeenCalledTimes(2);
    expect(figure()!.dataset.characterStatus).toBe('live');
  });

  it('keeps the picture without WebGL or after a lost context', async () => {
    webgl = false;
    await show(<Chat />);
    expect(figure()!.dataset.characterStatus).toBe('failed');
    expect(figure()!.querySelector('.bot-avatar-sprite')).not.toBeNull();
  });

  it('plays VRMA animations for matching bot_avatar_animate events only', async () => {
    const { socket, emit } = makeSocket();
    await show(<Chat socket={socket} />);
    await act(async () => {
      emit({ kind: 'event', type: 'bot_avatar_animate', bot_id: 'other-bot', animation: 'jump', loop: false });
      emit({ kind: 'event', type: 'bot_avatar_animate', bot_id: 'b1', animation: 'clapping' });
      emit({ kind: 'event', type: 'bot_avatar_animate', bot_id: 'b1', animation: 'thinking', loop: true });
    });
    expect(viewers[0]!.playAnimation!.mock.calls).toEqual([
      ['clapping', false],
      ['thinking', true],
    ]);
  });

  it('caches VRMA downloads per server and clip and forgets failures', async () => {
    getCharacterAnimation.mockRejectedValueOnce(new Error('offline'));
    await expect(fetchAnimation(api, 's', 'jump')).rejects.toThrow('offline');
    const [a, b] = await Promise.all([fetchAnimation(api, 's', 'jump'), fetchAnimation(api, 's', 'jump')]);
    expect(a).toBe(b);
    expect(getCharacterAnimation).toHaveBeenCalledTimes(2);
    expect(getCharacterAnimation).toHaveBeenLastCalledWith('jump');
  });
});
