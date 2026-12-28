// Who owns the transcript's scroll position: pinning, history paging, anchoring
// across prepends and trims, and which turns are mounted.
import { useCallback, useEffect, useLayoutEffect, useRef, useState, type WheelEvent } from 'react';
import type { TranscriptItem, RetryNotice } from '../../session/state';
import type { Turn } from '../../session/turns';
import { shouldAutoFill, shouldTrim, shouldUnpinOnWheel } from './transcriptPaging';
import {
  computeVirtualWindow,
  DEFAULT_TURN_HEIGHT,
  findPrependCount,
  pruneHeightCache,
  shiftWindowForPrepend,
  VIRTUALIZE_THRESHOLD,
  type VirtualWindow,
} from './transcriptVirtual';

const INITIAL_WINDOW: VirtualWindow = {
  virtualized: false,
  startIndex: 0,
  endIndex: -1,
  topSpacerPx: 0,
  bottomSpacerPx: 0,
  totalHeightPx: 0,
};

function sameWindow(a: VirtualWindow, b: VirtualWindow): boolean {
  return (
    a.virtualized === b.virtualized &&
    a.startIndex === b.startIndex &&
    a.endIndex === b.endIndex &&
    a.topSpacerPx === b.topSpacerPx &&
    a.bottomSpacerPx === b.bottomSpacerPx
  );
}

interface ScrollAnchor {
  turnId: string;
  offsetTop: number;
}

function captureAnchor(scrollEl: HTMLDivElement, listEl: HTMLDivElement | null): ScrollAnchor | null {
  if (!listEl) return null;
  const scrollRect = scrollEl.getBoundingClientRect();
  for (let i = 0; i < listEl.children.length; i++) {
    const child = listEl.children[i];
    if (!(child instanceof HTMLElement)) continue;
    const turnId = child.dataset.turnId;
    if (!turnId) continue;
    const rect = child.getBoundingClientRect();
    if (rect.height > 0 && rect.bottom > scrollRect.top + 1) {
      return { turnId, offsetTop: rect.top - scrollRect.top };
    }
  }
  return null;
}

function findMountedTurn(listEl: HTMLDivElement | null, turnId: string): HTMLElement | null {
  if (!listEl) return null;
  for (let i = 0; i < listEl.children.length; i++) {
    const child = listEl.children[i];
    if (child instanceof HTMLElement && child.dataset.turnId === turnId) {
      return child;
    }
  }
  return null;
}

export function useTranscriptScroll({
  items,
  turns,
  turnIds,
  sessionId,
  running,
  retry,
  loaded,
  hasMoreHistory,
  loadingOlder,
  onLoadMore,
  onTrimToLatest,
  onScrollbarWidth,
}: {
  items: TranscriptItem[];
  turns: Turn[];
  turnIds: string[];
  sessionId: string | null;
  running: boolean;
  retry: RetryNotice | null;
  loaded: boolean;
  hasMoreHistory: boolean;
  loadingOlder: boolean;
  onLoadMore?: () => void;
  onTrimToLatest?: () => void;
  onScrollbarWidth?: (width: number) => void;
}) {
  const scrollRef = useRef<HTMLDivElement>(null);
  const listWrapRef = useRef<HTMLDivElement>(null);
  const listRef = useRef<HTMLDivElement>(null);
  const stickRef = useRef(true);
  const [showJump, setShowJump] = useState(false);
  const prevFirstKeyRef = useRef<string | null>(null);
  const prevFirstTurnIdRef = useRef<string | null>(null);
  const anchorRef = useRef<ScrollAnchor | null>(null);
  const prevScrollRef = useRef<{ scrollHeight: number; scrollTop: number }>({ scrollHeight: 0, scrollTop: 0 });
  const scrollTopRef = useRef(0);
  const viewportHeightRef = useRef(0);
  const listOffsetTopRef = useRef(0);
  const heightsRef = useRef<Map<string, number>>(new Map());
  const observedTurnsRef = useRef<Set<Element>>(new Set());
  const turnObserverRef = useRef<ResizeObserver | null>(null);
  const scrollbarWidthRef = useRef(0);
  const [windowState, setWindowState] = useState<VirtualWindow>(INITIAL_WINDOW);

  const turnIdsRef = useRef(turnIds);
  turnIdsRef.current = turnIds;

  const autoFillHeightRef = useRef(-1);
  const autoFillUnchangedRef = useRef(0);
  const programmaticScrollTopRef = useRef<number | null>(null);

  const setScrollTopProgrammatically = (el: HTMLDivElement, top: number) => {
    el.scrollTop = top;
    programmaticScrollTopRef.current = Math.round(el.scrollTop);
  };

  // Content can grow below an unpinned reader without any scroll event.
  const offerJump = (el: HTMLDivElement) => {
    if (!stickRef.current) setShowJump(el.scrollHeight - el.scrollTop - el.clientHeight >= 96);
  };

  const prevSessionIdRef = useRef(sessionId);
  useEffect(() => {
    if (prevSessionIdRef.current === sessionId) return;
    prevSessionIdRef.current = sessionId;
    stickRef.current = true;
    prevFirstKeyRef.current = null;
    prevFirstTurnIdRef.current = null;
    anchorRef.current = null;
    scrollTopRef.current = 0;
    prevScrollRef.current = { scrollHeight: 0, scrollTop: 0 };
    setShowJump(false);
    heightsRef.current.clear();
    autoFillHeightRef.current = -1;
    autoFillUnchangedRef.current = 0;
    programmaticScrollTopRef.current = null;
    setWindowState(INITIAL_WINDOW);
  }, [sessionId]);

  const handleLoadMoreClick = () => {
    if (loadingOlder || !hasMoreHistory) return;
    const el = scrollRef.current;
    if (el) {
      scrollTopRef.current = el.scrollTop;
      prevScrollRef.current = { scrollHeight: el.scrollHeight, scrollTop: el.scrollTop };
      anchorRef.current = captureAnchor(el, listRef.current);
    }
    stickRef.current = false;
    autoFillHeightRef.current = -1;
    autoFillUnchangedRef.current = 0;
    onLoadMoreRef.current?.();
  };

  const onLoadMoreRef = useRef(onLoadMore);
  onLoadMoreRef.current = onLoadMore;
  const onScrollbarWidthRef = useRef(onScrollbarWidth);
  onScrollbarWidthRef.current = onScrollbarWidth;

  const syncWindow = () => {
    const el = scrollRef.current;
    if (el) {
      viewportHeightRef.current = el.clientHeight;
      scrollTopRef.current = el.scrollTop;
      const wrap = listWrapRef.current;
      if (wrap) {
        const offset = wrap.getBoundingClientRect().top - el.getBoundingClientRect().top + el.scrollTop;
        listOffsetTopRef.current = Math.max(0, offset);
      }
    }
    const next = computeVirtualWindow({
      turnIds: turnIdsRef.current,
      heights: heightsRef.current,
      scrollTop: scrollTopRef.current,
      viewportHeight: viewportHeightRef.current,
      listOffsetTop: listOffsetTopRef.current,
      stickToBottom: stickRef.current,
    });
    setWindowState((prev) => (sameWindow(prev, next) ? prev : next));
  };
  const syncWindowRef = useRef(syncWindow);
  syncWindowRef.current = syncWindow;

  const prependCount = findPrependCount(prevFirstTurnIdRef.current, turnIds);
  const effectiveWindow =
    windowState.virtualized && prependCount > 0
      ? shiftWindowForPrepend(windowState, turnIds, prependCount, heightsRef.current)
      : windowState;
  const effectiveVirtual = effectiveWindow.virtualized && turns.length > VIRTUALIZE_THRESHOLD;
  const startIndex = effectiveVirtual ? Math.min(effectiveWindow.startIndex, Math.max(0, turns.length - 1)) : 0;
  const endIndex = effectiveVirtual
    ? Math.max(startIndex, Math.min(effectiveWindow.endIndex, turns.length - 1))
    : turns.length - 1;
  const topSpacerPx = effectiveVirtual ? effectiveWindow.topSpacerPx : 0;
  const bottomSpacerPx = effectiveVirtual ? effectiveWindow.bottomSpacerPx : 0;
  const visibleTurns = effectiveVirtual ? turns.slice(startIndex, endIndex + 1) : turns;

  const onScroll = () => {
    const el = scrollRef.current;
    if (!el) return;
    const isProgrammatic =
      programmaticScrollTopRef.current !== null &&
      Math.abs(Math.round(el.scrollTop) - programmaticScrollTopRef.current) <= 1;
    programmaticScrollTopRef.current = null;
    const wasNearBottom = stickRef.current;
    // The box was resized (composer, keyboard) and this event is its scroll
    // clamp, not the reader leaving the bottom: stay pinned.
    if (wasNearBottom && el.clientHeight !== viewportHeightRef.current) {
      setScrollTopProgrammatically(el, el.scrollHeight);
      syncWindow();
      return;
    }
    const prevTop = scrollTopRef.current;
    scrollTopRef.current = el.scrollTop;
    prevScrollRef.current = { scrollHeight: el.scrollHeight, scrollTop: el.scrollTop };
    anchorRef.current = captureAnchor(el, listRef.current);
    const distanceFromBottom = el.scrollHeight - el.scrollTop - el.clientHeight;
    const nearBottom = distanceFromBottom < 96;
    const scrolledUp = !isProgrammatic && el.scrollTop < prevTop - 1;
    if (scrolledUp) stickRef.current = false;
    else if (distanceFromBottom <= 16) stickRef.current = true;
    else if (!nearBottom) stickRef.current = false;
    setShowJump(!nearBottom);
    syncWindow();
    if (!isProgrammatic && el.scrollTop < 240 && hasMoreHistory && !loadingOlder) {
      onLoadMore?.();
    } else if (
      !isProgrammatic &&
      shouldTrim({
        wasNearBottom,
        nearBottom: stickRef.current,
        loadingOlder,
        itemCount: items.length,
        scrollHeight: el.scrollHeight,
        clientHeight: el.clientHeight,
      })
    ) {
      onTrimToLatest?.();
    }
  };

  useLayoutEffect(() => {
    const el = scrollRef.current;
    if (!el) return;
    pruneHeightCache(heightsRef.current, turnIds);

    // Measure mounted turns synchronously before paint so newly revealed overscan turns
    // and pre-virtualized turns have exact heights before ResizeObserver fires.
    const listEl = listRef.current;
    const scrollRect = el.getBoundingClientRect();
    let mountScrollDelta = 0;
    if (listEl) {
      for (let i = 0; i < listEl.children.length; i++) {
        const child = listEl.children[i];
        if (!(child instanceof HTMLElement)) continue;
        const turnId = child.dataset.turnId;
        if (!turnId) continue;
        const elRect = child.getBoundingClientRect();
        if (elRect.height <= 0) continue;
        const newHeight = Math.round(elRect.height);
        const oldHeight = heightsRef.current.get(turnId);
        if (oldHeight === newHeight) continue;
        heightsRef.current.set(turnId, newHeight);
        if (!stickRef.current && elRect.bottom <= scrollRect.top + 1) {
          if (oldHeight !== undefined) {
            mountScrollDelta += newHeight - oldHeight;
          } else if (effectiveVirtual) {
            mountScrollDelta += newHeight - DEFAULT_TURN_HEIGHT;
          }
        }
      }
    }

    const firstKey = items[0]?.key ?? null;
    if (stickRef.current) {
      setScrollTopProgrammatically(el, el.scrollHeight);
    } else if (prevFirstKeyRef.current && firstKey && firstKey !== prevFirstKeyRef.current) {
      // Preserve viewport anchor seamlessly when older messages are prepended or trimmed.
      const anchor = anchorRef.current;
      const anchorEl = anchor ? findMountedTurn(listEl, anchor.turnId) : null;
      const anchorRect = anchorEl ? anchorEl.getBoundingClientRect() : null;
      if (anchor && anchorRect && anchorRect.height > 0) {
        const shift = anchorRect.top - scrollRect.top - anchor.offsetTop;
        if (shift !== 0) {
          setScrollTopProgrammatically(el, Math.max(0, el.scrollTop + shift));
        }
      } else {
        const delta = el.scrollHeight - prevScrollRef.current.scrollHeight;
        setScrollTopProgrammatically(el, Math.max(0, prevScrollRef.current.scrollTop + delta));
      }
    } else if (mountScrollDelta !== 0) {
      setScrollTopProgrammatically(el, Math.max(0, el.scrollTop + mountScrollDelta));
    }

    offerJump(el);
    scrollTopRef.current = el.scrollTop;
    prevFirstKeyRef.current = firstKey;
    prevFirstTurnIdRef.current = turnIds[0] ?? null;
    prevScrollRef.current = { scrollHeight: el.scrollHeight, scrollTop: el.scrollTop };
    anchorRef.current = captureAnchor(el, listEl);
    const sbw = Math.max(0, el.offsetWidth - el.clientWidth);
    if (sbw !== scrollbarWidthRef.current) {
      scrollbarWidthRef.current = sbw;
      onScrollbarWidthRef.current?.(sbw);
    }
    syncWindow();
    if (autoFillHeightRef.current >= 0 && el.scrollHeight > autoFillHeightRef.current) {
      autoFillUnchangedRef.current = 0;
    }
    if (
      shouldAutoFill({
        loaded,
        hasMoreHistory,
        loadingOlder,
        scrollHeight: el.scrollHeight,
        clientHeight: el.clientHeight,
        lastRequestedHeight: autoFillHeightRef.current,
        unchangedPages: autoFillUnchangedRef.current,
      })
    ) {
      if (autoFillHeightRef.current >= 0 && el.scrollHeight <= autoFillHeightRef.current) {
        autoFillUnchangedRef.current += 1;
      } else {
        autoFillUnchangedRef.current = 0;
      }
      autoFillHeightRef.current = el.scrollHeight;
      onLoadMoreRef.current?.();
    }
  }, [items, turnIds, startIndex, endIndex, effectiveVirtual, running, retry, loaded, hasMoreHistory, loadingOlder]);

  // Keep pinned to the bottom when the viewport shrinks (on-screen keyboard) and track viewport height.
  useEffect(() => {
    const el = scrollRef.current;
    if (!el || typeof ResizeObserver === 'undefined') return;
    const observer = new ResizeObserver(() => {
      viewportHeightRef.current = el.clientHeight;
      if (stickRef.current) {
        setScrollTopProgrammatically(el, el.scrollHeight);
        scrollTopRef.current = el.scrollTop;
      }
      const sbw = Math.max(0, el.offsetWidth - el.clientWidth);
      if (sbw !== scrollbarWidthRef.current) {
        scrollbarWidthRef.current = sbw;
        onScrollbarWidthRef.current?.(sbw);
      }
      syncWindowRef.current();
    });
    observer.observe(el);
    return () => observer.disconnect();
  }, []);

  // Shared ResizeObserver measuring mounted turn heights for accurate virtualization & anchor stability.
  useEffect(() => {
    if (typeof ResizeObserver === 'undefined') return;
    const observer = new ResizeObserver((entries) => {
      const scrollEl = scrollRef.current;
      if (!scrollEl) return;
      const scrollRect = scrollEl.getBoundingClientRect();
      let anyChanged = false;
      let scrollDelta = 0;

      for (const entry of entries) {
        const target = entry.target as HTMLElement;
        const turnId = target.dataset.turnId;
        if (!turnId) continue;
        const measured = entry.borderBoxSize?.[0]?.blockSize ?? target.getBoundingClientRect().height;
        if (measured <= 0) continue;
        const newHeight = Math.round(measured);
        const oldHeight = heightsRef.current.get(turnId);
        if (oldHeight === newHeight) continue;
        heightsRef.current.set(turnId, newHeight);
        anyChanged = true;

        if (!stickRef.current) {
          const elRect = target.getBoundingClientRect();
          if (elRect.bottom <= scrollRect.top + 1) {
            scrollDelta += newHeight - (oldHeight ?? DEFAULT_TURN_HEIGHT);
          }
        }
      }

      if (!anyChanged) return;
      if (stickRef.current) {
        setScrollTopProgrammatically(scrollEl, scrollEl.scrollHeight);
        scrollTopRef.current = scrollEl.scrollTop;
      } else if (scrollDelta !== 0) {
        setScrollTopProgrammatically(scrollEl, Math.max(0, scrollEl.scrollTop + scrollDelta));
        scrollTopRef.current = scrollEl.scrollTop;
      }
      offerJump(scrollEl);
      prevScrollRef.current = { scrollHeight: scrollEl.scrollHeight, scrollTop: scrollEl.scrollTop };
      anchorRef.current = captureAnchor(scrollEl, listRef.current);
      syncWindowRef.current();
    });
    turnObserverRef.current = observer;
    const observed = observedTurnsRef.current;
    return () => {
      observer.disconnect();
      observed.clear();
      turnObserverRef.current = null;
    };
  }, []);

  // Keep the shared ResizeObserver attached to exactly the currently mounted turn elements.
  useLayoutEffect(() => {
    const observer = turnObserverRef.current;
    const listEl = listRef.current;
    if (!observer || !listEl) return;
    const next = new Set<Element>();
    for (let i = 0; i < listEl.children.length; i++) {
      const child = listEl.children[i]!;
      if (child instanceof HTMLElement && child.dataset.turnId) {
        next.add(child);
        if (!observedTurnsRef.current.has(child)) {
          observer.observe(child);
        }
      }
    }
    for (const prev of observedTurnsRef.current) {
      if (!next.has(prev)) {
        observer.unobserve(prev);
      }
    }
    observedTurnsRef.current = next;
  }, [startIndex, endIndex, turnIds]);

  const jump = () => {
    const el = scrollRef.current;
    if (!el) return;
    stickRef.current = true;
    syncWindow();
    el.scrollTo({ top: el.scrollHeight, behavior: 'smooth' });
  };

  const handleScrubTo = useCallback((scrollTop: number) => {
    const el = scrollRef.current;
    if (!el) return;
    setScrollTopProgrammatically(el, scrollTop);
    const distanceFromBottom = el.scrollHeight - el.scrollTop - el.clientHeight;
    stickRef.current = distanceFromBottom <= 16;
    setShowJump(distanceFromBottom >= 96);
    syncWindowRef.current();
  }, []);

  const onWheel = (e: WheelEvent<HTMLDivElement>) => {
    if (shouldUnpinOnWheel(e.deltaY, e.target, e.currentTarget)) stickRef.current = false;
  };

  return {
    scrollRef,
    listWrapRef,
    listRef,
    showJump,
    visibleTurns,
    startIndex,
    topSpacerPx,
    bottomSpacerPx,
    onScroll,
    onWheel,
    jump,
    handleScrubTo,
    handleLoadMoreClick,
  };
}
