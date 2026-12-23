// @vitest-environment happy-dom
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { BotContext } from '../../../../api/botContext';
import type { BotContextHandle, BotContextProgress } from '../../../../session/useBotContext';
import { BotContextUpdateCard, DONE_MS, progressFraction } from './BotContextUpdateCard';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let host: HTMLDivElement;
let root: Root;
const onOpen = vi.fn();

beforeEach(() => {
  vi.useFakeTimers();
  host = document.createElement('div');
  document.body.append(host);
  root = createRoot(host);
});
afterEach(async () => {
  await act(async () => root.unmount());
  host.remove();
  vi.useRealTimers();
});

async function show(updating: boolean, progress: BotContextProgress | null = null, lastError: string | null = null) {
  const context = { data: { updating, last_error: lastError } as BotContext, progress } as BotContextHandle;
  await act(async () => root.render(<BotContextUpdateCard context={context} onOpen={onOpen} />));
  await act(async () => vi.advanceTimersByTime(50));
}

const card = () => host.querySelector('[data-testid="bot-context-update-card"]');
const bar = () => host.querySelector<HTMLElement>('[data-testid="bot-context-update-bar"]')!.style.transform;
const announced = () => host.querySelector('[role="status"]')!.textContent;
const at = (stage: BotContextProgress['stage'], chunk: number, extra: Partial<BotContextProgress> = {}) => ({
  stage,
  chunk,
  chunks: 9,
  ...extra,
});

describe('BotContextUpdateCard', () => {
  it('is absent while nothing runs, whatever failed before', async () => {
    await show(false, null, 'old failure');
    expect(card()).toBeNull();
    expect(announced()).toBe('');
  });

  it('shows the stage and part, and opens the page', async () => {
    await show(false);
    await show(true);
    expect(card()!.textContent).toContain('Starting…');
    await show(true, at('verifying', 8));
    expect(card()!.textContent).toContain('Updating Bot Context…');
    expect(card()!.textContent).toContain('Verifying');
    expect(card()!.textContent).toContain('part 8 of 9');
    expect(card()!.className).toContain('snake-border-glow');
    expect(announced()).toBe('Updating Bot Context');
    await act(async () => card()!.querySelector('button')!.click());
    expect(onOpen).toHaveBeenCalled();
  });

  it('never moves the bar backwards within a run', async () => {
    await show(true, at('verifying', 2));
    const reached = bar();
    await show(true, at('reading', 2));
    expect(bar()).toBe(reached);
    await show(true, at('reading', 3));
    expect(bar()).not.toBe(reached);
    const order = (['reading', 'extracting', 'verifying', 'saving'] as const).map((s) => progressFraction(at(s, 1)));
    expect(order).toEqual([...order].sort((a, b) => a - b));
    expect(progressFraction(at('saving', 1))).toBeLessThan(progressFraction(at('reading', 2)));
  });

  it('calms down while waiting for a slot', async () => {
    await show(true, at('extracting', 1, { queued: true }));
    expect(card()!.getAttribute('data-state')).toBe('waiting');
    expect(card()!.textContent).toContain('Waiting for a free slot');
    expect(card()!.className).not.toContain('snake-border');
    expect(card()!.innerHTML).not.toContain('shimmer-progress');
  });

  it('confirms success briefly, then closes', async () => {
    await show(true, at('saving', 9));
    await show(false);
    expect(card()!.textContent).toContain('Bot Context updated');
    expect(announced()).toBe('Bot Context updated');
    await act(async () => vi.advanceTimersByTime(DONE_MS));
    await act(async () => vi.advanceTimersByTime(500));
    expect(card()).toBeNull();
  });

  it('keeps a failure, still, until dismissed', async () => {
    await show(true, at('extracting', 1));
    await show(false, null, 'model refused');
    await act(async () => vi.advanceTimersByTime(DONE_MS * 5));
    expect(card()!.textContent).toContain('model refused');
    expect(card()!.className).not.toContain('snake-border');
    await act(async () => host.querySelector<HTMLButtonElement>('button[aria-label="Dismiss"]')!.click());
    await act(async () => vi.advanceTimersByTime(500));
    expect(card()).toBeNull();
  });
});
