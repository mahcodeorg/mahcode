// @vitest-environment happy-dom
import { act, createRef } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { Turn } from '../../session/turns';
import {
  computeRailMetrics,
  computeThumbGeometry,
  computeTickPositions,
  formatTurnPreview,
  IDLE_HIDE_DELAY_MS,
  MAX_PREVIEW_CHARS,
  MAX_VISIBLE_TICKS,
  MIN_THUMB_HEIGHT_PX,
  ratioToScrollTop,
  TranscriptPositionRail,
} from './TranscriptPositionRail';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

function makeTurn(index: number, userText?: string): Turn {
  return {
    id: `turn-${index}`,
    userItem:
      userText !== undefined
        ? { kind: 'user', key: `u-${index}`, text: userText }
        : null,
    items: [],
    finalAssistantItem: null,
    trailingItems: [],
    status: 'completed',
    startedAt: null,
    endedAt: null,
    durationMs: null,
  };
}

function makeTurns(count: number, textFn = (i: number) => `Prompt for turn ${i + 1}`): Turn[] {
  return Array.from({ length: count }, (_, i) => makeTurn(i, textFn(i)));
}

function mockScrollMetrics(
  el: HTMLDivElement,
  metrics: { scrollTop: number; scrollHeight: number; clientHeight: number },
) {
  let scrollTop = metrics.scrollTop;
  Object.defineProperty(el, 'scrollHeight', { configurable: true, get: () => metrics.scrollHeight });
  Object.defineProperty(el, 'clientHeight', { configurable: true, get: () => metrics.clientHeight });
  Object.defineProperty(el, 'scrollTop', {
    configurable: true,
    get: () => scrollTop,
    set: (v: number) => {
      scrollTop = Math.max(0, Math.min(v, Math.max(0, metrics.scrollHeight - metrics.clientHeight)));
    },
  });
}

describe('TranscriptPositionRail pure helpers', () => {
  it('computes scrollability and active turn metrics', () => {
    expect(computeRailMetrics(0, 500, 420, 5).scrollable).toBe(false);
    expect(computeRailMetrics(0, 1200, 400, 1).scrollable).toBe(false);

    const mid = computeRailMetrics(400, 1200, 400, 5);
    expect(mid.scrollable).toBe(true);
    expect(mid.maxScroll).toBe(800);
    expect(mid.progress).toBeCloseTo(0.5);
    expect(mid.thumbRatio).toBeCloseTo(1 / 3);
    expect(mid.activeTurnIndex).toBe(2);

    const end = computeRailMetrics(800, 1200, 400, 5);
    expect(end.activeTurnIndex).toBe(4);
  });

  it('downsamples ticks cleanly when turn count exceeds max', () => {
    expect(computeTickPositions(0)).toEqual([]);
    expect(computeTickPositions(1)).toEqual([]);

    const exact = computeTickPositions(5);
    expect(exact).toHaveLength(5);
    expect(exact[0]).toEqual({ turnIndex: 0, ratio: 0 });
    expect(exact[4]).toEqual({ turnIndex: 4, ratio: 1 });

    const sampled = computeTickPositions(120);
    expect(sampled.length).toBe(MAX_VISIBLE_TICKS);
    expect(sampled[0]!.turnIndex).toBe(0);
    expect(sampled[sampled.length - 1]!.turnIndex).toBe(119);
    for (let i = 1; i < sampled.length; i++) {
      expect(sampled[i]!.turnIndex).toBeGreaterThan(sampled[i - 1]!.turnIndex);
    }
  });

  it('computes thumb geometry with minimum height and clamped bounds', () => {
    const tiny = computeThumbGeometry(200, 0.5, 0.01);
    expect(tiny.heightPx).toBe(MIN_THUMB_HEIGHT_PX);
    expect(tiny.topPx).toBeCloseTo((200 - MIN_THUMB_HEIGHT_PX) / 2);

    const half = computeThumbGeometry(200, 1, 0.5);
    expect(half.heightPx).toBe(100);
    expect(half.topPx).toBe(100);
  });

  it('formats and truncates turn user previews', () => {
    expect(formatTurnPreview(undefined)).toBeNull();
    expect(formatTurnPreview(makeTurn(0))).toBeNull();
    expect(formatTurnPreview(makeTurn(0, '   hello\n   world  '))).toBe('hello world');

    const longText = 'A'.repeat(MAX_PREVIEW_CHARS + 20);
    const truncated = formatTurnPreview(makeTurn(0, longText));
    expect(truncated).not.toBeNull();
    expect(truncated!.length).toBeLessThanOrEqual(MAX_PREVIEW_CHARS);
    expect(truncated!.endsWith('…')).toBe(true);
  });

  it('clamps ratioToScrollTop', () => {
    expect(ratioToScrollTop(-0.2, 1000)).toBe(0);
    expect(ratioToScrollTop(0.5, 1000)).toBe(500);
    expect(ratioToScrollTop(1.5, 1000)).toBe(1000);
  });
});

describe('TranscriptPositionRail component', () => {
  let host: HTMLDivElement;
  let scrollEl: HTMLDivElement;
  let root: Root;

  beforeEach(() => {
    vi.useFakeTimers();
    host = document.createElement('div');
    scrollEl = document.createElement('div');
    document.body.appendChild(scrollEl);
    document.body.appendChild(host);
    root = createRoot(host);
  });

  afterEach(() => {
    act(() => root.unmount());
    host.remove();
    scrollEl.remove();
    vi.useRealTimers();
    vi.restoreAllMocks();
  });

  function renderRail(opts: {
    turns: Turn[];
    hasMoreHistory?: boolean;
    onScrubTo?: (top: number) => void;
    scrollTop?: number;
    scrollHeight?: number;
    clientHeight?: number;
    sessionKey?: string | null;
  }) {
    const scrollRef = createRef<HTMLDivElement>();
    (scrollRef as { current: HTMLDivElement | null }).current = scrollEl;
    mockScrollMetrics(scrollEl, {
      scrollTop: opts.scrollTop ?? 0,
      scrollHeight: opts.scrollHeight ?? 2000,
      clientHeight: opts.clientHeight ?? 500,
    });
    const onScrubTo =
      opts.onScrubTo ??
      vi.fn((top: number) => {
        scrollEl.scrollTop = top;
      });
    act(() => {
      root.render(
        <TranscriptPositionRail
          scrollRef={scrollRef}
          turns={opts.turns}
          hasMoreHistory={opts.hasMoreHistory}
          onScrubTo={onScrubTo}
          sessionKey={opts.sessionKey}
        />,
      );
    });
    return { onScrubTo };
  }

  it('stays hidden when not scrollable or fewer than 2 turns', () => {
    renderRail({ turns: makeTurns(1), scrollHeight: 2000, clientHeight: 500 });
    expect(host.querySelector('[data-testid="transcript-position-rail"]')).toBeNull();

    renderRail({ turns: makeTurns(5), scrollHeight: 560, clientHeight: 500 });
    expect(host.querySelector('[data-testid="transcript-position-rail"]')).toBeNull();
  });

  it('renders accessible slider semantics and optional earlier-history indicator', () => {
    renderRail({ turns: makeTurns(6), hasMoreHistory: true, scrollTop: 750, scrollHeight: 2000, clientHeight: 500 });

    const rail = host.querySelector('[data-testid="transcript-position-rail"]');
    expect(rail).not.toBeNull();
    expect(rail?.className).toContain('opacity-35');
    expect(host.querySelector('[data-testid="rail-earlier-indicator"]')).not.toBeNull();

    const slider = host.querySelector('[role="slider"]');
    expect(slider?.getAttribute('aria-orientation')).toBe('vertical');
    expect(slider?.getAttribute('aria-label')).toBe('Transcript position');
    expect(slider?.getAttribute('aria-valuemin')).toBe('1');
    expect(slider?.getAttribute('aria-valuemax')).toBe('6');
    expect(slider?.getAttribute('aria-valuenow')).toBe('4');
  });

  it('rises to full opacity while scrolling and returns to idle after delay', () => {
    renderRail({ turns: makeTurns(5) });
    const rail = host.querySelector('[data-testid="transcript-position-rail"]')!;
    expect(rail.className).toContain('opacity-35');

    act(() => {
      scrollEl.dispatchEvent(new Event('scroll'));
    });
    expect(rail.className).toContain('opacity-100');

    act(() => {
      vi.advanceTimersByTime(IDLE_HIDE_DELAY_MS);
    });
    expect(rail.className).toContain('opacity-35');
  });

  it('shows hover tooltip with turn number, preview, and earlier hint near top', () => {
    renderRail({ turns: makeTurns(5, (i) => `User message ${i + 1}`), hasMoreHistory: true });
    const slider = host.querySelector('[role="slider"]') as HTMLElement;
    const track = slider.firstElementChild as HTMLElement;
    vi.spyOn(track, 'getBoundingClientRect').mockReturnValue({
      top: 100,
      bottom: 300,
      left: 0,
      right: 24,
      width: 24,
      height: 200,
      x: 0,
      y: 100,
      toJSON: () => ({}),
    } as DOMRect);

    act(() => {
      slider.dispatchEvent(new PointerEvent('pointerover', { bubbles: true }));
      slider.dispatchEvent(new PointerEvent('pointermove', { bubbles: true, clientY: 110 }));
    });
    const tooltip = host.querySelector('[data-testid="rail-tooltip"]');
    expect(tooltip?.textContent).toContain('Turn 1 / 5');
    expect(tooltip?.textContent).toContain('· earlier');
    expect(tooltip?.textContent).toContain('User message 1');
  });

  it('scrubs proportionally on pointer drag and supports keyboard navigation', () => {
    const onScrubTo = vi.fn((top: number) => {
      scrollEl.scrollTop = top;
    });
    renderRail({ turns: makeTurns(5), scrollTop: 0, scrollHeight: 1500, clientHeight: 500, onScrubTo });
    const slider = host.querySelector('[role="slider"]') as HTMLElement;
    const track = slider.firstElementChild as HTMLElement;
    vi.spyOn(track, 'getBoundingClientRect').mockReturnValue({
      top: 0,
      bottom: 200,
      left: 0,
      right: 24,
      width: 24,
      height: 200,
      x: 0,
      y: 0,
      toJSON: () => ({}),
    } as DOMRect);

    act(() => {
      slider.dispatchEvent(new PointerEvent('pointerdown', { bubbles: true, button: 0, clientY: 100, pointerId: 1 }));
    });
    expect(onScrubTo).toHaveBeenCalledWith(500);

    act(() => {
      slider.dispatchEvent(new PointerEvent('pointermove', { bubbles: true, clientY: 150, pointerId: 1 }));
    });
    expect(onScrubTo).toHaveBeenLastCalledWith(750);

    act(() => {
      slider.dispatchEvent(new PointerEvent('pointerup', { bubbles: true, pointerId: 1 }));
    });

    act(() => {
      slider.dispatchEvent(new KeyboardEvent('keydown', { key: 'Home', bubbles: true }));
    });
    expect(onScrubTo).toHaveBeenLastCalledWith(0);

    act(() => {
      slider.dispatchEvent(new KeyboardEvent('keydown', { key: 'End', bubbles: true }));
    });
    expect(onScrubTo).toHaveBeenLastCalledWith(1000);

    act(() => {
      slider.dispatchEvent(new KeyboardEvent('keydown', { key: 'ArrowUp', bubbles: true }));
    });
    expect(onScrubTo).toHaveBeenLastCalledWith(750);

    act(() => {
      slider.dispatchEvent(new KeyboardEvent('keydown', { key: 'ArrowDown', bubbles: true }));
    });
    expect(onScrubTo).toHaveBeenLastCalledWith(1000);
  });

  it('keeps click/drag scrubbing working if setPointerCapture throws', () => {
    const onScrubTo = vi.fn((top: number) => {
      scrollEl.scrollTop = top;
    });
    renderRail({ turns: makeTurns(5), scrollTop: 0, scrollHeight: 1500, clientHeight: 500, onScrubTo });
    const slider = host.querySelector('[role="slider"]') as HTMLElement;
    const track = slider.firstElementChild as HTMLElement;
    vi.spyOn(track, 'getBoundingClientRect').mockReturnValue({
      top: 0,
      bottom: 200,
      left: 0,
      right: 24,
      width: 24,
      height: 200,
      x: 0,
      y: 0,
      toJSON: () => ({}),
    } as DOMRect);
    slider.setPointerCapture = vi.fn(() => {
      throw new DOMException('Invalid pointerId', 'NotFoundError');
    });
    slider.hasPointerCapture = vi.fn(() => true);
    slider.releasePointerCapture = vi.fn(() => {
      throw new DOMException('Invalid pointerId', 'InvalidStateError');
    });

    act(() => {
      slider.dispatchEvent(new PointerEvent('pointerdown', { bubbles: true, button: 0, clientY: 100, pointerId: 42 }));
    });
    expect(onScrubTo).toHaveBeenCalledWith(500);
    expect(host.querySelector('[data-testid="rail-tooltip"]')).not.toBeNull();

    act(() => {
      slider.dispatchEvent(new PointerEvent('pointermove', { bubbles: true, clientY: 160, pointerId: 42 }));
    });
    expect(onScrubTo).toHaveBeenLastCalledWith(800);

    act(() => {
      slider.dispatchEvent(new PointerEvent('pointerup', { bubbles: true, pointerId: 42 }));
    });
    expect(host.querySelector('[data-testid="rail-tooltip"]')).toBeNull();
  });

  it('resets dragging, hover, and scroll-active state when sessionKey changes', () => {
    const turns = makeTurns(5);
    renderRail({ turns, sessionKey: 'session-a' });
    const slider = host.querySelector('[role="slider"]') as HTMLElement;

    act(() => {
      scrollEl.dispatchEvent(new Event('scroll'));
      slider.dispatchEvent(new PointerEvent('pointerover', { bubbles: true }));
      slider.dispatchEvent(new PointerEvent('pointerdown', { bubbles: true, button: 0, clientY: 50, pointerId: 1 }));
    });
    expect(host.querySelector('[data-testid="transcript-position-rail"]')?.className).toContain('opacity-100');
    expect(host.querySelector('[data-testid="rail-tooltip"]')).not.toBeNull();

    renderRail({ turns, sessionKey: 'session-b' });
    const railAfter = host.querySelector('[data-testid="transcript-position-rail"]');
    expect(railAfter?.className).toContain('opacity-35');
    expect(host.querySelector('[data-testid="rail-tooltip"]')).toBeNull();
  });
});
