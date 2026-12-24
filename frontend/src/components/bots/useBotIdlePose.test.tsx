// @vitest-environment happy-dom
import { act, type ReactNode } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { BotAvatar } from './BotAvatar';
import { BotAvatarPicker } from './BotAvatarPicker';
import {
  BOT_IDLE_POSES,
  IDLE_POSE_HOLD_MS,
  IDLE_POSE_WAIT_MS,
  idlePoseDuration,
  pickIdlePose,
  type BotIdlePose,
} from './useBotIdlePose';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

/** With `Math.random() === 0`: the shortest wait and the shortest hold. */
const WAIT = IDLE_POSE_WAIT_MS.min;
const HOLD = IDLE_POSE_HOLD_MS.min;

let container: HTMLDivElement;
let root: Root;
let reduced: boolean;
let reducedListeners: Set<() => void>;
let visibility: DocumentVisibilityState;

beforeEach(() => {
  vi.useFakeTimers();
  vi.spyOn(Math, 'random').mockReturnValue(0);
  reduced = false;
  reducedListeners = new Set();
  visibility = 'visible';
  vi.spyOn(window, 'matchMedia').mockImplementation(
    () =>
      ({
        get matches() {
          return reduced;
        },
        addEventListener: (_: string, listener: () => void) => reducedListeners.add(listener),
        removeEventListener: (_: string, listener: () => void) => reducedListeners.delete(listener),
      }) as unknown as MediaQueryList,
  );
  vi.spyOn(document, 'visibilityState', 'get').mockImplementation(() => visibility);
  container = document.createElement('div');
  document.body.appendChild(container);
  root = createRoot(container);
});

afterEach(() => {
  act(() => root.unmount());
  container.remove();
  vi.useRealTimers();
  vi.restoreAllMocks();
});

const render = (node: ReactNode) => act(() => root.render(node));
const advance = (ms: number) => act(() => void vi.advanceTimersByTime(ms));
const sprites = () => Array.from(container.querySelectorAll<HTMLElement>('.bot-avatar-sprite'));
const poses = () => sprites().map((sprite) => sprite.getAttribute('data-bot-pose'));
const setVisibility = (next: DocumentVisibilityState) =>
  act(() => {
    visibility = next;
    document.dispatchEvent(new Event('visibilitychange'));
  });
const setReducedMotion = (next: boolean) =>
  act(() => {
    reduced = next;
    reducedListeners.forEach((listener) => listener());
  });

describe('idle pose selection', () => {
  it('never repeats the previous pose and can reach every other one', () => {
    for (const previous of [null, ...BOT_IDLE_POSES]) {
      const picked = new Set([0, 0.25, 0.5, 0.75, 0.999].map((r) => pickIdlePose(previous, r)));
      expect([...picked].sort()).toEqual(BOT_IDLE_POSES.filter((p) => p !== previous).sort());
    }
  });

  it('keeps waits and holds within their ranges', () => {
    expect(idlePoseDuration(IDLE_POSE_WAIT_MS, 0)).toBe(6000);
    expect(idlePoseDuration(IDLE_POSE_WAIT_MS, 1)).toBe(15000);
    expect(idlePoseDuration(IDLE_POSE_HOLD_MS, 0)).toBe(1000);
    expect(idlePoseDuration(IDLE_POSE_HOLD_MS, 1)).toBe(2500);
  });
});

describe('BotAvatar idle glances', () => {
  it('shows a pose after the wait, then returns to the idle face', () => {
    render(<BotAvatar icon="avatar:200" />);
    advance(WAIT - 1);
    expect(poses()).toEqual([null]);
    advance(1);
    expect(poses()).toEqual(['thinking']);
    expect(sprites()[0]!.style.getPropertyValue('--bot-pose-frame')).toBe('40%');
    expect(container.firstElementChild!.getAttribute('data-bot-mood')).toBe('idle');
    advance(HOLD);
    expect(poses()).toEqual([null]);
    expect(sprites()[0]!.style.getPropertyValue('--bot-pose-frame')).toBe('');
  });

  it('does not repeat a pose twice in a row, including across a mood change', () => {
    render(<BotAvatar icon="avatar:200" />);
    const seen: (string | null)[] = [];
    for (let i = 0; i < 3; i++) {
      advance(WAIT);
      seen.push(...poses());
      advance(HOLD);
    }
    render(<BotAvatar icon="avatar:200" mood="thinking" />);
    render(<BotAvatar icon="avatar:200" />);
    advance(WAIT);
    seen.push(...poses());
    expect(seen).toEqual<BotIdlePose[]>(['thinking', 'happy', 'thinking', 'happy']);
  });

  it('times each avatar on its own', () => {
    vi.mocked(Math.random).mockReturnValueOnce(0).mockReturnValueOnce(0.5);
    render(
      <>
        <BotAvatar icon="avatar:200" />
        <BotAvatar icon="avatar:201" />
      </>,
    );
    advance(WAIT);
    expect(poses()).toEqual(['thinking', null]);
    advance(idlePoseDuration(IDLE_POSE_WAIT_MS, 0.5) - WAIT);
    expect(poses()).toEqual([null, 'thinking']);
  });

  it('drops the pose at once on a mood change, without bringing it back', () => {
    render(<BotAvatar icon="avatar:200" />);
    advance(WAIT);
    render(<BotAvatar icon="avatar:200" mood="question" />);
    expect(poses()).toEqual([null]);
    expect(vi.getTimerCount()).toBe(0);
    render(<BotAvatar icon="avatar:200" />);
    expect(poses()).toEqual([null]);
  });

  it.each([
    ['thinking', <BotAvatar icon="avatar:200" mood="thinking" />],
    ['happy', <BotAvatar icon="avatar:200" mood="happy" />],
    ['question', <BotAvatar icon="avatar:200" mood="question" />],
    ['sleepy', <BotAvatar icon="avatar:200" mood="sleepy" />],
    ['animate={false}', <BotAvatar icon="avatar:200" animate={false} />],
    ['compacting', <BotAvatar icon="avatar:200" compacting />],
    ['picker tiles', <BotAvatarPicker value="avatar:200" onChange={() => undefined} />],
  ])('runs no timers for %s', (_, node) => {
    render(node);
    expect(vi.getTimerCount()).toBe(0);
    advance(IDLE_POSE_WAIT_MS.max);
    expect(poses().every((pose) => pose === null)).toBe(true);
  });

  it('stops under reduced motion and follows the setting while open', () => {
    reduced = true;
    render(<BotAvatar icon="avatar:200" />);
    expect(vi.getTimerCount()).toBe(0);
    setReducedMotion(false);
    advance(WAIT);
    expect(poses()).toEqual(['thinking']);
    setReducedMotion(true);
    expect(poses()).toEqual([null]);
    expect(vi.getTimerCount()).toBe(0);
  });

  it('pauses while the page is hidden', () => {
    render(<BotAvatar icon="avatar:200" />);
    advance(WAIT);
    setVisibility('hidden');
    expect(poses()).toEqual([null]);
    expect(vi.getTimerCount()).toBe(0);
    setVisibility('visible');
    advance(WAIT);
    expect(poses()).toEqual(['happy']);
  });

  it('cleans up timers and listeners on unmount', () => {
    const removed = vi.spyOn(document, 'removeEventListener');
    render(<BotAvatar icon="avatar:200" />);
    advance(WAIT);
    render(null);
    expect(vi.getTimerCount()).toBe(0);
    expect(reducedListeners.size).toBe(0);
    expect(removed).toHaveBeenCalledWith('visibilitychange', expect.any(Function));
  });
});
