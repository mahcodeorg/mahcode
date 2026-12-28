// Who owns the transcript's scroll position: pinning, history paging, anchoring
// across prepends and trims, and which turns are mounted.
import { useCallback, useEffect, useLayoutEffect, useRef, useState, type WheelEvent } from 'react';
import type { TranscriptItem, RetryNotice } from '../../session/state';
import type { Turn } from '../../session/turns';
import { anchorShift, captureAnchor, type ScrollAnchor } from './scrollAnchor';
import { shouldAutoFill, shouldTrim, shouldUnpinOnWheel } from './transcriptPaging';
import {
  computeVirtualWindow,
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

/** Older pages load while at least this much is still above the reader. */
function loadAheadPx(viewport: number): number {
  return Math.max(3000, viewport * 4);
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
  const prevFirstTurnIdRef = useRef<string | null>(null);
  const anchorRef = useRef<ScrollAnchor | null>(null);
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

  const prevFirstKeyRef = useRef<string | null>(null);
  const autoFillHeightRef = useRef(-1);
  const autoFillUnchangedRef = useRef(0);
  const programmaticScrollTopRef = useRef<number | null>(null);

  const setScrollTopProgrammatically = (el: HTMLDivElement, top: number) => {
    el.scrollTop = top;
    programmaticScrollTopRef.current = Math.round(el.scrollTop);
    scrollTopRef.current = el.scrollTop;
  };

  const anchorHere = (el: HTMLDivElement) => {
    anchorRef.current = captureAnchor(el, listRef.current);
  };

  /** The one correction after any layout change: stay at the bottom, or stay put. */
  const holdPosition = (el: HTMLDivElement, prepended = false) => {
    if (stickRef.current) {
      setScrollTopProgrammatically(el, el.scrollHeight);
    } else if (anchorRef.current) {
      // With nothing mounted to hold (a jump into unmounted history), a prepend
      // still moves the reader by what it added.
      const shift = anchorShift(el, anchorRef.current) ?? (prepended ? el.scrollHeight - anchorRef.current.scrollHeight : 0);
      if (Math.abs(shift) >= 0.5) setScrollTopProgrammatically(el, Math.max(0, el.scrollTop + shift));
    }
    anchorHere(el);
  };
  const holdPositionRef = useRef(holdPosition);
  holdPositionRef.current = holdPosition;

  // Content can grow below an unpinned reader without any scroll event.
  const offerJump = (el: HTMLDivElement) => {
    if (!stickRef.current) setShowJump(el.scrollHeight - el.scrollTop - el.clientHeight >= 96);
  };

  const prevSessionIdRef = useRef(sessionId);
  useEffect(() => {
    if (prevSessionIdRef.current === sessionId) return;
    prevSessionIdRef.current = sessionId;
    stickRef.current = true;
    prevFirstTurnIdRef.current = null;
    prevFirstKeyRef.current = null;
    anchorRef.current = null;
    scrollTopRef.current = 0;
    setShowJump(false);
    heightsRef.current.clear();
    autoFillHeightRef.current = -1;
    autoFillUnchangedRef.current = 0;
    programmaticScrollTopRef.current = null;
    setWindowState(INITIAL_WINDOW);
  }, [sessionId]);

  const handleLoadMoreClick = () => {
    if (loadingOlder || !hasMoreHistory) return;
    stickRef.current = false;
    if (scrollRef.current) anchorHere(scrollRef.current);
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
    // Correct what changed since the last capture before anchoring anew.
    if (!stickRef.current && anchorRef.current) holdPosition(el);
    else anchorHere(el);
    const distanceFromBottom = el.scrollHeight - el.scrollTop - el.clientHeight;
    const nearBottom = distanceFromBottom < 96;
    // Content shrinking below a pinned reader moves the view up too, but leaves
    // it at the very bottom; only the reader can move away from it.
    const scrolledUp = !isProgrammatic && el.scrollTop < prevTop - 1 && distanceFromBottom > 1;
    if (scrolledUp) stickRef.current = false;
    else if (distanceFromBottom <= 16) stickRef.current = true;
    else if (!nearBottom) stickRef.current = false;
    setShowJump(!nearBottom);
    syncWindow();
    if (!isProgrammatic && !stickRef.current && el.scrollTop < loadAheadPx(el.clientHeight) && hasMoreHistory && !loadingOlder) {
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

    // Measure mounted turns before paint so the window is computed from real heights.
    const listEl = listRef.current;
    for (const child of listEl?.children ?? []) {
      const turnId = (child as HTMLElement).dataset.turnId;
      const height = Math.round(child.getBoundingClientRect().height);
      if (turnId && height > 0) heightsRef.current.set(turnId, height);
    }
    const firstKey = items[0]?.key ?? null;
    holdPosition(el, prevFirstKeyRef.current !== null && firstKey !== prevFirstKeyRef.current);
    prevFirstKeyRef.current = firstKey;
    offerJump(el);
    scrollTopRef.current = el.scrollTop;
    prevFirstTurnIdRef.current = turnIds[0] ?? null;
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
    } else if (!stickRef.current && loaded && hasMoreHistory && !loadingOlder && el.scrollTop < loadAheadPx(el.clientHeight)) {
      // A reader at the very top sends no more scroll events: keep loading ahead of them.
      onLoadMoreRef.current?.();
    }
  }, [items, turnIds, startIndex, endIndex, effectiveVirtual, running, retry, loaded, hasMoreHistory, loadingOlder]);

  // Keep pinned to the bottom when the viewport shrinks (on-screen keyboard) and track viewport height.
  useEffect(() => {
    const el = scrollRef.current;
    if (!el || typeof ResizeObserver === 'undefined') return;
    const observer = new ResizeObserver(() => {
      viewportHeightRef.current = el.clientHeight;
      // Also covers content that changes without a render of this hook (images, unfolding).
      holdPositionRef.current(el);
      offerJump(el);
      const sbw = Math.max(0, el.offsetWidth - el.clientWidth);
      if (sbw !== scrollbarWidthRef.current) {
        scrollbarWidthRef.current = sbw;
        onScrollbarWidthRef.current?.(sbw);
      }
      syncWindowRef.current();
    });
    observer.observe(el);
    if (el.firstElementChild) observer.observe(el.firstElementChild);
    return () => observer.disconnect();
  }, []);

  // Shared ResizeObserver measuring mounted turn heights for accurate virtualization & anchor stability.
  useEffect(() => {
    if (typeof ResizeObserver === 'undefined') return;
    const observer = new ResizeObserver((entries) => {
      const scrollEl = scrollRef.current;
      if (!scrollEl) return;
      let anyChanged = false;
      for (const entry of entries) {
        const target = entry.target as HTMLElement;
        const turnId = target.dataset.turnId;
        const measured = entry.borderBoxSize?.[0]?.blockSize ?? target.getBoundingClientRect().height;
        if (!turnId || measured <= 0 || heightsRef.current.get(turnId) === Math.round(measured)) continue;
        heightsRef.current.set(turnId, Math.round(measured));
        anyChanged = true;
      }

      if (!anyChanged) return;
      holdPositionRef.current(scrollEl);
      offerJump(scrollEl);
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
    anchorRef.current = captureAnchor(el, listRef.current);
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
