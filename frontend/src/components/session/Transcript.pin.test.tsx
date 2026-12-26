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
  return { size, scroller, scroll, unmount: () => act(async () => root.unmount()) };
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
});
