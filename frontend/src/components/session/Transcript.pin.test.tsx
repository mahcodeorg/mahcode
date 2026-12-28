// @vitest-environment happy-dom
import { act } from 'react';
import { createRoot } from 'react-dom/client';
import { afterEach, describe, expect, it, vi } from 'vitest';
import type { TranscriptItem } from '../../session/state';
import { Transcript } from './Transcript';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const items: TranscriptItem[] = [{ kind: 'user', key: 'u1', text: 'hi' }];

afterEach(() => {
  vi.restoreAllMocks();
  document.body.innerHTML = '';
});

async function mount() {
  const size = { client: 600, scroll: 2000 };
  vi.spyOn(HTMLElement.prototype, 'clientHeight', 'get').mockImplementation(() => size.client);
  vi.spyOn(HTMLElement.prototype, 'scrollHeight', 'get').mockImplementation(() => size.scroll);
  const host = document.body.appendChild(document.createElement('div'));
  const root = createRoot(host);
  await act(async () => root.render(<Transcript items={items} running={false} retry={null} loaded />));
  const scroller = host.querySelector<HTMLDivElement>('.overscroll-contain')!;
  const scroll = (top: number) =>
    act(async () => {
      scroller.scrollTop = top;
      scroller.dispatchEvent(new Event('scroll', { bubbles: true }));
    });
  const rerender = (nextItems: TranscriptItem[], running = false) =>
    act(async () => root.render(<Transcript items={nextItems} running={running} retry={null} loaded />));
  return { size, scroller, scroll, rerender, unmount: () => act(async () => root.unmount()) };
}

describe('Transcript bottom pin', () => {
  it('stays pinned when the composer or keyboard shrinks the box under a scroll event', async () => {
    const t = await mount();
    t.size.client = 400;
    await t.scroll(1388);
    expect(t.scroller.scrollTop).toBe(2000);
    await t.unmount();
  });

  it('keeps the place of a reader who scrolled up', async () => {
    const t = await mount();
    await t.scroll(500);
    t.size.client = 400;
    await t.scroll(500);
    expect(t.scroller.scrollTop).toBe(500);
    await t.unmount();
  });

  it('unpins on a tiny upward scroll inside the 96px zone and does not bounce back', async () => {
    const t = await mount();
    // Initialize at the clamped bottom (2000 - 600 = 1400), since happy-dom does not clamp scrollTop = 2000.
    await t.scroll(1400);
    // Scroll up 25px from bottom (1400 -> 1375).
    await t.scroll(1375);
    expect(t.scroller.scrollTop).toBe(1375);

    // New content arrives and triggers useLayoutEffect; must stay at 1375, not jump to bottom.
    t.size.scroll = 2200;
    await t.rerender([...items, { kind: 'user', key: 'u2', text: 'more' }]);
    expect(t.scroller.scrollTop).toBe(1375);
    await t.unmount();
  });

  it('preserves unpinned state when nudging down between 16px and 96px from bottom', async () => {
    const t = await mount();
    // Scroll up 60px from bottom (1400 -> 1340).
    await t.scroll(1340);
    expect(t.scroller.scrollTop).toBe(1340);

    // Nudge down to 30px from bottom (1370): still outside the 16px pin threshold.
    await t.scroll(1370);
    expect(t.scroller.scrollTop).toBe(1370);

    t.size.scroll = 2200;
    await t.rerender([...items, { kind: 'user', key: 'u2', text: 'more' }]);
    expect(t.scroller.scrollTop).toBe(1370);
    await t.unmount();
  });

  it('re-pins when scrolling back within 16px of the bottom', async () => {
    const t = await mount();
    // Unpin with a tiny upward scroll.
    await t.scroll(1375);
    t.size.scroll = 2100;
    await t.rerender([...items, { kind: 'user', key: 'u2', text: 'more' }]);
    expect(t.scroller.scrollTop).toBe(1375);

    // Scroll back within 16px of the bottom (2100 - 600 = 1500; 1490 is 10px away).
    await t.scroll(1490);
    t.size.scroll = 2400;
    await t.rerender([...items, { kind: 'user', key: 'u2', text: 'more' }, { kind: 'user', key: 'u3', text: 'latest' }]);
    expect(t.scroller.scrollTop).toBe(2400);
    await t.unmount();
  });

  it('unpins immediately on upward wheel event before streaming growth snaps back', async () => {
    const t = await mount();
    t.scroller.scrollTop = 1400;
    await act(async () => {
      t.scroller.dispatchEvent(new WheelEvent('wheel', { deltaY: -40, bubbles: true }));
    });
    // Streaming grows scrollHeight before a scroll event fires; must stay at 1400.
    t.size.scroll = 2600;
    await t.rerender([...items, { kind: 'user', key: 'u2', text: 'streaming chunk' }], true);
    expect(t.scroller.scrollTop).toBe(1400);
    await t.unmount();
  });

  it('stays pinned when wheeling up on a non-overflowing transcript or at scrollTop 0', async () => {
    const t = await mount();
    t.size.scroll = 400;
    t.size.client = 600;
    t.scroller.scrollTop = 0;
    await act(async () => {
      t.scroller.dispatchEvent(new WheelEvent('wheel', { deltaY: -40, bubbles: true }));
    });
    t.size.scroll = 1200;
    await t.rerender([...items, { kind: 'user', key: 'u2', text: 'overflows now' }], true);
    expect(t.scroller.scrollTop).toBe(1200);
    await t.unmount();
  });

  it('stays pinned when wheeling up inside a nested scrollable child', async () => {
    const t = await mount();
    t.scroller.scrollTop = 1400;
    const child = document.createElement('div');
    child.style.overflowY = 'auto';
    child.scrollTop = 50;
    const svg = document.createElementNS('http://www.w3.org/2000/svg', 'svg');
    child.appendChild(svg);
    t.scroller.appendChild(child);
    await act(async () => {
      svg.dispatchEvent(new WheelEvent('wheel', { deltaY: -40, bubbles: true }));
    });
    t.size.scroll = 2600;
    await t.rerender([...items, { kind: 'user', key: 'u2', text: 'streaming chunk' }], true);
    expect(t.scroller.scrollTop).toBe(2600);
    await t.unmount();
  });

  // A nudge too small to show the button unpins; what arrives afterwards must not
  // pile up below the fold with nothing saying so (the chat looks frozen).
  it('offers Jump to latest when content grows below an unpinned reader', async () => {
    const t = await mount();
    await t.scroll(1400);
    await t.scroll(1375);
    const button = () => document.querySelector('[aria-label="Jump to latest"]');
    expect(button()).toBeNull();
    t.size.scroll = 2600;
    await t.rerender([...items, { kind: 'user', key: 'u2', text: 'streaming chunk' }], true);
    expect(t.scroller.scrollTop).toBe(1375);
    expect(button()).not.toBeNull();
    await t.unmount();
  });

  // Closing the activity details or folding a turn: the browser clamps scrollTop,
  // which arrives as a scroll event that moved up.
  it('stays pinned when content shrinks at the bottom', async () => {
    const t = await mount();
    await t.scroll(1400);
    t.size.scroll = 1700;
    await t.scroll(1100);
    t.size.scroll = 2400;
    await t.rerender([...items, { kind: 'user', key: 'u2', text: 'later' }]);
    expect(t.scroller.scrollTop).toBe(2400);
    await t.unmount();
  });

  it('still unpins on a 2px scroll up right after content shrank', async () => {
    const t = await mount();
    await t.scroll(1400);
    t.size.scroll = 1700;
    await t.scroll(1100);
    await t.scroll(1098);
    t.size.scroll = 2400;
    await t.rerender([...items, { kind: 'user', key: 'u2', text: 'later' }]);
    expect(t.scroller.scrollTop).toBe(1098);
    await t.unmount();
  });
});
