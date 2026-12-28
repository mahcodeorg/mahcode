// @vitest-environment happy-dom
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { TranscriptItem } from '../../session/state';
import { Transcript } from './Transcript';
import { DEFAULT_TURN_HEIGHT, TURN_GAP_PX, VIRTUALIZE_THRESHOLD } from './transcriptVirtual';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

function userItems(ids: readonly string[]): TranscriptItem[] {
  return ids.map((id) => ({ kind: 'user' as const, key: id, text: `message ${id}` }));
}

function makeIds(count: number, prefix: string, start = 0): string[] {
  return Array.from({ length: count }, (_, i) => `${prefix}-${start + i}`);
}

class MockResizeObserver {
  static instances: MockResizeObserver[] = [];
  callback: ResizeObserverCallback;
  targets = new Set<Element>();

  constructor(callback: ResizeObserverCallback) {
    this.callback = callback;
    MockResizeObserver.instances.push(this);
  }

  observe(target: Element) {
    this.targets.add(target);
  }

  unobserve(target: Element) {
    this.targets.delete(target);
  }

  disconnect() {
    this.targets.clear();
  }

  fireFor(elements: Element[], heightOf: (el: Element) => number) {
    const entries = elements.map((target) => {
      const h = heightOf(target);
      return {
        target,
        borderBoxSize: [{ blockSize: h, inlineSize: 600 }],
        contentRect: { width: 600, height: h, top: 0, left: 0, right: 600, bottom: h, x: 0, y: 0 },
      } as unknown as ResizeObserverEntry;
    });
    this.callback(entries, this as unknown as ResizeObserver);
  }
}

interface LayoutModel {
  scrollHeight: number;
  clientHeight: number;
  scrollTop: number;
  heights: Map<string, number>;
}

function installGlobalLayoutMock(model: LayoutModel) {
  const isScroller = (el: Element) => el.classList?.contains('overflow-y-auto');

  vi.spyOn(HTMLElement.prototype, 'clientHeight', 'get').mockImplementation(function (this: HTMLElement) {
    return isScroller(this) ? model.clientHeight : 0;
  });
  vi.spyOn(HTMLElement.prototype, 'scrollHeight', 'get').mockImplementation(function (this: HTMLElement) {
    return isScroller(this) ? model.scrollHeight : 0;
  });
  vi.spyOn(HTMLElement.prototype, 'scrollTop', 'get').mockImplementation(function (this: HTMLElement) {
    return isScroller(this) ? model.scrollTop : 0;
  });
  vi.spyOn(HTMLElement.prototype, 'scrollTop', 'set').mockImplementation(function (this: HTMLElement, v: number) {
    if (isScroller(this)) {
      model.scrollTop = Math.max(0, Math.min(v, Math.max(0, model.scrollHeight - model.clientHeight)));
    }
  });

  const rect = (top: number, height: number): DOMRect =>
    ({
      top,
      bottom: top + height,
      left: 0,
      right: 600,
      width: 600,
      height,
      x: 0,
      y: top,
      toJSON: () => ({}),
    }) as DOMRect;

  const isListWrap = (el: Element) =>
    el.children.length > 0 && Array.from(el.children).some((c) => c.classList?.contains('space-y-5'));

  const original = HTMLElement.prototype.getBoundingClientRect;
  vi.spyOn(HTMLElement.prototype, 'getBoundingClientRect').mockImplementation(function (this: HTMLElement) {
    if (isScroller(this)) return rect(0, model.clientHeight);
    if (isListWrap(this)) return rect(-model.scrollTop, model.scrollHeight);
    const turnId = this.dataset?.turnId;
    if (turnId) {
      const h = model.heights.get(turnId) ?? DEFAULT_TURN_HEIGHT;
      const listEl = this.parentElement;
      if (listEl) {
        const spacer = listEl.previousElementSibling as HTMLElement | null;
        const spacerH = spacer ? parseFloat(spacer.style.height || '0') || 0 : 0;
        let offset = spacerH;
        for (let i = 0; i < listEl.children.length; i++) {
          const sibling = listEl.children[i] as HTMLElement;
          if (sibling === this) break;
          const sid = sibling.dataset?.turnId;
          offset += (sid ? model.heights.get(sid) ?? DEFAULT_TURN_HEIGHT : DEFAULT_TURN_HEIGHT) + TURN_GAP_PX;
        }
        return rect(offset - model.scrollTop, h);
      }
    }
    return original.call(this);
  });
}

function mountedTurnIds(host: HTMLDivElement): string[] {
  return Array.from(host.querySelectorAll<HTMLElement>('[data-turn-id]')).map((el) => el.dataset.turnId!);
}

describe('Transcript scroll anchoring & virtualization stability', () => {
  let host: HTMLDivElement;
  let root: Root;
  const originalRO = globalThis.ResizeObserver;

  beforeEach(() => {
    MockResizeObserver.instances = [];
    globalThis.ResizeObserver = MockResizeObserver as unknown as typeof ResizeObserver;
    host = document.createElement('div');
    document.body.appendChild(host);
    root = createRoot(host);
  });

  afterEach(() => {
    act(() => root.unmount());
    host.remove();
    globalThis.ResizeObserver = originalRO;
    vi.restoreAllMocks();
  });

  it('keeps visible turns mounted and preserves anchor scrollTop when prepending while virtualized', () => {
    const initialIds = makeIds(40, 'new');
    const heights = new Map<string, number>();
    for (const id of initialIds) heights.set(id, 200);
    const stride = 200 + TURN_GAP_PX;

    const model: LayoutModel = {
      scrollHeight: 40 * stride,
      clientHeight: 600,
      scrollTop: 0,
      heights,
    };
    installGlobalLayoutMock(model);

    act(() => {
      root.render(
        <Transcript
          items={userItems(initialIds)}
          running={false}
          retry={null}
          loaded
          hasMoreHistory
          sessionId="virt-prepend"
        />,
      );
    });

    const scroller = host.querySelector('.overflow-y-auto') as HTMLDivElement;

    // Scroll into the middle of the list so virtualization activates.
    model.scrollTop = 20 * stride;
    act(() => {
      scroller.dispatchEvent(new Event('scroll'));
    });

    const beforeIds = mountedTurnIds(host);
    expect(beforeIds.length).toBeGreaterThan(0);
    expect(beforeIds.length).toBeLessThan(initialIds.length);
    const anchorTurnId = beforeIds[Math.floor(beforeIds.length / 2)]!;
    const anchorOffsetBefore = host
      .querySelector(`[data-turn-id="${anchorTurnId}"]`)!
      .getBoundingClientRect().top;

    // Prepend 10 older turns (unmeasured in heightsRef, so shiftWindowForPrepend adds DEFAULT_TURN_HEIGHT + TURN_GAP_PX each).
    const olderIds = makeIds(10, 'old');
    for (const id of olderIds) heights.set(id, 200);
    const estimatedAddedHeight = 10 * (DEFAULT_TURN_HEIGHT + TURN_GAP_PX);
    model.scrollHeight = 50 * stride;

    act(() => {
      root.render(
        <Transcript
          items={userItems([...olderIds, ...initialIds])}
          running={false}
          retry={null}
          loaded
          hasMoreHistory={false}
          sessionId="virt-prepend"
        />,
      );
    });

    // The previously visible anchor turn stayed mounted and at the exact same viewport pixel.
    expect(mountedTurnIds(host)).toContain(anchorTurnId);
    expect(model.scrollTop).toBe(20 * stride + estimatedAddedHeight);
    const anchorOffsetAfter = host
      .querySelector(`[data-turn-id="${anchorTurnId}"]`)!
      .getBoundingClientRect().top;
    expect(anchorOffsetAfter).toBe(anchorOffsetBefore);
  });

  it('measures newly mounted taller turns synchronously in useLayoutEffect so ResizeObserver does not double-adjust', () => {
    const ids = makeIds(30, 't');
    const heights = new Map<string, number>();
    for (const id of ids) heights.set(id, DEFAULT_TURN_HEIGHT);
    const stride = DEFAULT_TURN_HEIGHT + TURN_GAP_PX;

    const model: LayoutModel = {
      scrollHeight: 30 * stride,
      clientHeight: 500,
      scrollTop: 0,
      heights,
    };
    installGlobalLayoutMock(model);

    act(() => {
      root.render(
        <Transcript
          items={userItems(ids)}
          running={false}
          retry={null}
          loaded
          hasMoreHistory={false}
          sessionId="sync-measure"
        />,
      );
    });

    const scroller = host.querySelector('.overflow-y-auto') as HTMLDivElement;

    // Scroll to turn 20 so virtualization activates and bottom turns are measured.
    model.scrollTop = 20 * stride;
    act(() => {
      scroller.dispatchEvent(new Event('scroll'));
    });

    const beforeMounted = new Set(mountedTurnIds(host));
    // Scroll up enough to reveal previously unmounted turns above the viewport,
    // and make those newly mounted turns much taller (400px instead of 140px).
    const scrollTarget = 12 * stride;
    model.scrollTop = scrollTarget;
    let extraHeight = 0;
    for (let i = 0; i < 15; i++) {
      const id = `t-${i}`;
      if (!beforeMounted.has(id)) {
        heights.set(id, 400);
        extraHeight += 400 - DEFAULT_TURN_HEIGHT;
      }
    }
    model.scrollHeight += extraHeight;

    act(() => {
      scroller.dispatchEvent(new Event('scroll'));
    });

    const afterScrollTop = model.scrollTop;
    // Because newly mounted turns above the viewport were taller than DEFAULT_TURN_HEIGHT,
    // useLayoutEffect compensated scrollTop synchronously BEFORE paint (moved down).
    expect(afterScrollTop).toBeGreaterThan(scrollTarget);

    // Now fire ResizeObserver for all mounted turn elements with the exact same heights.
    const turnObserver = MockResizeObserver.instances.find((ro) =>
      Array.from(ro.targets).some((t) => (t as HTMLElement).dataset?.turnId),
    );
    expect(turnObserver).toBeTruthy();

    act(() => {
      turnObserver!.fireFor(
        Array.from(turnObserver!.targets),
        (el) => heights.get((el as HTMLElement).dataset.turnId!) ?? DEFAULT_TURN_HEIGHT,
      );
    });

    // ResizeObserver must be a complete no-op on mount (zero post-paint jump).
    expect(model.scrollTop).toBe(afterScrollTop);
  });

  it('does not trigger onLoadMore or onTrimToLatest on programmatic scroll events', () => {
    const onLoadMore = vi.fn();
    const onTrimToLatest = vi.fn();
    const ids = makeIds(70, 'u');

    const model: LayoutModel = {
      scrollHeight: 5000,
      clientHeight: 500,
      scrollTop: 0,
      heights: new Map(),
    };
    installGlobalLayoutMock(model);

    act(() => {
      root.render(
        <Transcript
          items={userItems(ids)}
          running={false}
          retry={null}
          loaded
          hasMoreHistory
          onLoadMore={onLoadMore}
          onTrimToLatest={onTrimToLatest}
          sessionId="prog-scroll"
        />,
      );
    });

    const scroller = host.querySelector('.overflow-y-auto') as HTMLDivElement;
    onLoadMore.mockClear();

    // User scrolls near top -> triggers onLoadMore.
    model.scrollTop = 50;
    act(() => {
      scroller.dispatchEvent(new Event('scroll'));
    });
    expect(onLoadMore).toHaveBeenCalled();
    onLoadMore.mockClear();

    // Re-render with prepended item whose anchor shift keeps scrollTop < 240
    // via setScrollTopProgrammatically.
    model.scrollHeight = 5050;
    act(() => {
      root.render(
        <Transcript
          items={userItems(['pre-1', ...ids])}
          running={false}
          retry={null}
          loaded
          hasMoreHistory
          onLoadMore={onLoadMore}
          onTrimToLatest={onTrimToLatest}
          sessionId="prog-scroll"
        />,
      );
    });
    // The page landed with the reader still near the top, so the next one is
    // already requested; the programmatic scroll event must add nothing to that.
    onLoadMore.mockClear();
    // programmaticScrollTopRef is now set. Firing scroll at that exact top is programmatic -> ignored.
    const progTop = model.scrollTop;
    expect(progTop).toBeLessThan(240);
    act(() => {
      scroller.dispatchEvent(new Event('scroll'));
    });
    expect(onLoadMore).not.toHaveBeenCalled();
    expect(onTrimToLatest).not.toHaveBeenCalled();

    // A subsequent genuine user scroll at the same top IS not programmatic -> triggers onLoadMore.
    act(() => {
      scroller.dispatchEvent(new Event('scroll'));
    });
    // (`useSession` drops repeats while one is in flight.)
    expect(onLoadMore).toHaveBeenCalled();
  });

  it('measures heights before crossing VIRTUALIZE_THRESHOLD so prepend does not collapse or snap to bottom', () => {
    const initialCount = VIRTUALIZE_THRESHOLD - 2; // 10 <= 12
    const initialIds = makeIds(initialCount, 'cur');
    const heights = new Map<string, number>();
    for (const id of initialIds) heights.set(id, 300);
    const stride = 300 + TURN_GAP_PX;
    const onTrimToLatest = vi.fn();

    const model: LayoutModel = {
      scrollHeight: initialCount * stride,
      clientHeight: 500,
      scrollTop: 0,
      heights,
    };
    installGlobalLayoutMock(model);

    act(() => {
      root.render(
        <Transcript
          items={userItems(initialIds)}
          running={false}
          retry={null}
          loaded
          hasMoreHistory
          onTrimToLatest={onTrimToLatest}
          sessionId="cross-threshold"
        />,
      );
    });

    const scroller = host.querySelector('.overflow-y-auto') as HTMLDivElement;

    // User scrolls away from bottom before crossing threshold.
    model.scrollTop = 100;
    act(() => {
      scroller.dispatchEvent(new Event('scroll'));
    });

    // Now prepend 10 older turns, pushing total count from 10 -> 20 (> VIRTUALIZE_THRESHOLD).
    const olderIds = makeIds(10, 'old');
    for (const id of olderIds) heights.set(id, 300);
    model.scrollHeight = 20 * stride;

    act(() => {
      root.render(
        <Transcript
          items={userItems([...olderIds, ...initialIds])}
          running={false}
          retry={null}
          loaded
          hasMoreHistory={false}
          onTrimToLatest={onTrimToLatest}
          sessionId="cross-threshold"
        />,
      );
    });

    // Must remain anchored near scrollTop = 100 + 10 * stride = 3300, NOT snapped to bottom (5900).
    expect(model.scrollTop).toBeGreaterThan(2500);
    expect(model.scrollTop).toBeLessThan(model.scrollHeight - model.clientHeight - 500);
    expect(onTrimToLatest).not.toHaveBeenCalled();
  });
});
