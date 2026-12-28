import { clsx } from 'clsx';
import { AccessCard } from '../bots/access/AccessCard';
import { AccessNoticesContext } from '../bots/access/accessNotices';
import { AlertTriangle, ArrowDown, Eye, Info, Layers, Pencil, RotateCw, Send } from 'lucide-react';
import { memo, useCallback, useContext, useEffect, useLayoutEffect, useMemo, useRef, useState, useSyncExternalStore, type ReactNode } from 'react';
import type { BotView } from '../../api/bots';
import { splitAttachments } from '../../lib/attachments';
import { SentFiles } from './FileChips';
import { formatDuration } from '../../lib/format';
import { parseMailboxMessage } from '../../lib/mailboxMessage';
import { parseQuotaLimitCard } from '../../lib/quotaLimitCard';
import { parseScheduledPing } from '../../lib/scheduledPing';
import { parseWorkerFeedback } from '../../lib/workerFeedback';
import type { ActivitySource } from '../../session/activity';
import type { SessionStore } from '../../session/sessionStore';
import type { AssistantItem, NoticeItem, RetryNotice, TranscriptItem } from '../../session/state';
import type { WaitingMessage } from '../../api/types';
import { WaitingContext, WaitingNote } from './WaitingNote';
import { projectTurns, turnExpandKey } from '../../session/turns';
import { Spinner } from '../ui/primitives';
import { CopyButton } from '../ui/CopyButton';
import { ActivityLine } from './ActivityLine';
import { SentImage } from './Attachments';
import { TranscriptSessionContext } from './ImagePreviews';
import { Markdown } from './Markdown';
import { MailboxCard } from './MailboxCard';
import { QuotaLimitCard } from './QuotaLimitCard';
import { ScheduledPingCard } from './ScheduledPingCard';
import { SessionStoreContext } from './sessionStoreContext';
import { ThinkingBlock } from './ThinkingBlock';
import { ToolCard } from './ToolCard';
import { TurnHeader } from './TurnHeader';
import { WorkerFeedbackCard } from './WorkerFeedbackCard';
import { OriginMessageRow } from './timeline/TimelineRow';
import { BotDirectoryContext } from '../bots/botDirectory';
import { BotMailCard } from './timeline/BotMailCard';
import { FoldedSentMail, OpenSenderContext, ReplyToContext, SentMailCard } from './timeline/SentMailCard';
import { toolSegmentsWithMail } from './timeline/mailSegments';
import { botMail, ManagerSessionContext } from './timeline/botMail';
import { QuietToolGroup } from './tools/QuietToolGroup';
import { SessionEmptyState } from './SessionEmptyState';
import { TranscriptPositionRail } from './TranscriptPositionRail';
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
import { ErrorText } from '../ui/ErrorText';

export { SessionStoreContext };

type LiveSlice = 'full' | 'meta-only' | 'content-only';

const noopSubscribe = () => () => {};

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

const NO_WAITING: WaitingMessage[] = [];

export function Transcript({
  items,
  running,
  retry,
  loaded,
  footer,
  emptyText = 'Send a message to get started.',
  insetRight = 0,
  activity,
  hasMoreHistory = false,
  loadingOlder = false,
  onLoadMore,
  onTrimToLatest,
  onContinue,
  onScrollbarWidth,
  onEditMessage,
  onOpenSession,
  sessionId = null,
  sessionStore = null,
  bot = null,
  model = null,
  onOpenCompactorSettings,
  waiting = NO_WAITING,
  onForceSend,
  compacting = false,
  summarizing = false,
  compactingSince = null,
  onRemoveWaiting,
  onEditWaiting,
  managerSessionId = null,
}: {
  items: TranscriptItem[];
  running: boolean;
  retry: RetryNotice | null;
  loaded: boolean;
  footer?: ReactNode;
  emptyText?: string;
  /** Right padding that keeps content clear of a floating card in the gutter. */
  insetRight?: number;
  /** Session state for the live activity line shown while `running`. */
  activity?: ActivitySource;
  hasMoreHistory?: boolean;
  loadingOlder?: boolean;
  onLoadMore?: () => void;
  onTrimToLatest?: () => void;
  /** Resume after a failed turn; shows a Continue button on a trailing error notice. */
  onContinue?: () => void;
  onScrollbarWidth?: (width: number) => void;
  /** Optional edit-and-resend callback for user messages. */
  onEditMessage?: (text: string) => void;
  /** Optional callback to open an origin session from an agent-to-agent card. */
  onOpenSession?: (sessionId: string) => void;
  /** Session the items belong to (image previews fetch through it). */
  sessionId?: string | null;
  /** Optional external store for narrow per-item streaming subscriptions. */
  sessionStore?: SessionStore | null;
  /** Optional bot metadata when rendering a Project Bot session. */
  bot?: BotView | null;
  /** Currently selected model id (for bot empty-state setup summary). */
  model?: string | null;
  /** Optional callback to open the bot's compactor settings modal from the empty state. */
  onOpenCompactorSettings?: () => void;
  /** The session that manages this one; its messages are tasks, not mail from another bot. */
  managerSessionId?: string | null;
  /** Messages the running turn has not picked up yet. */
  waiting?: WaitingMessage[];
  /** Interrupt the running work to deliver a waiting message. */
  onForceSend?: (messageId: string) => boolean;
  /** A compaction runs: waiting messages say so, with its elapsed time. */
  compacting?: boolean;
  compactingSince?: number | null;
  /** The chat is being summarized for a model switch. */
  summarizing?: boolean;
  /** Take back, or take back to edit, a message held for a compaction. */
  onRemoveWaiting?: (messageId: string) => void;
  onEditWaiting?: (messageId: string, text: string) => void;
}) {
  const waitingValue = useMemo(
    () => ({ waiting, onForce: onForceSend, compacting, summarizing, compactingSince, onRemove: onRemoveWaiting, onEdit: onEditWaiting }),
    [waiting, onForceSend, compacting, summarizing, compactingSince, onRemoveWaiting, onEditWaiting],
  );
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
  const [expandedTurns, setExpandedTurns] = useState<Record<string, boolean>>({});
  const [windowState, setWindowState] = useState<VirtualWindow>(INITIAL_WINDOW);

  const turns = useMemo(
    // While a switch summary is written nothing works on the last turn.
    () => projectTurns(items, { running: running && !summarizing, turnStartedAt: activity?.turnStartedAt ?? null }),
    [items, running, summarizing, activity?.turnStartedAt],
  );
  const turnIds = useMemo(() => turns.map((turn) => turn.id), [turns]);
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
    setExpandedTurns({});
    heightsRef.current.clear();
    autoFillHeightRef.current = -1;
    autoFillUnchangedRef.current = 0;
    programmaticScrollTopRef.current = null;
    setWindowState(INITIAL_WINDOW);
  }, [sessionId]);

  const toggleTurn = (expandKey: string) => {
    setExpandedTurns((prev) => ({ ...prev, [expandKey]: !prev[expandKey] }));
  };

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

  const firstOriginKey = useMemo(() => {
    for (const item of items) {
      if (item.kind === 'user' && item.originSessionId) return item.key;
    }
    return null;
  }, [items]);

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

  const last = items[items.length - 1];
  const streamingVisible = last?.kind === 'assistant' && last.streaming;

  return (
    <ManagerSessionContext.Provider value={managerSessionId}>
    <OpenSenderContext.Provider value={onOpenSession}>
    <SessionStoreContext.Provider value={sessionStore}>
    <TranscriptSessionContext.Provider value={sessionId}>
    <div className="relative min-h-0 flex-1">
      <div ref={scrollRef} onScroll={onScroll} onWheel={(e) => { if (shouldUnpinOnWheel(e.deltaY, e.target, e.currentTarget)) stickRef.current = false; }} className="scroll-thin h-full overflow-y-auto overscroll-contain [overflow-anchor:none]" style={insetRight ? { paddingRight: insetRight } : undefined}>
        <div className={clsx('px-4 py-6 sm:px-8', loaded && items.length === 0 && !running && 'flex min-h-full flex-col justify-center')}>
          <div className={clsx('mx-auto w-full', bot && loaded && items.length === 0 && !running ? 'max-w-[50rem]' : 'max-w-[46rem]')}>
          {(loadingOlder || hasMoreHistory) && items.length > 0 && (
            <div className="mb-4 flex justify-center text-xs text-muted">
              {loadingOlder ? (
                <span className="flex items-center gap-2">
                  <Spinner className="h-3.5 w-3.5" /> Loading earlier messages…
                </span>
              ) : (
                <button
                  type="button"
                  onClick={handleLoadMoreClick}
                  className="rounded-md px-2.5 py-1 text-xs text-muted transition-colors hover:bg-raised hover:text-fg focus-visible:outline-none focus-visible:ring-1 focus-visible:ring-accent"
                >
                  Load earlier messages
                </button>
              )}
            </div>
          )}
          {!loaded && items.length === 0 && (
            <div className="flex justify-center py-10 text-muted">
              <Spinner className="h-5 w-5" />
            </div>
          )}
          {loaded && items.length === 0 && !running && (
            <SessionEmptyState
              emptyText={emptyText}
              bot={bot}
              model={model}
              onOpenCompactorSettings={onOpenCompactorSettings}
            />
          )}
          <div ref={listWrapRef}>
            {topSpacerPx > 0 && <div style={{ height: topSpacerPx }} aria-hidden="true" />}
            <WaitingContext.Provider value={waitingValue}>
            <div ref={listRef} className="space-y-5">
              {visibleTurns.map((turn) => {
                const isRunning = turn.status === 'running';
                const expandKey = turnExpandKey(turn);
                const expanded = isRunning || Boolean(expandedTurns[expandKey]);
                const failedErrors =
                  !expanded && turn.status === 'failed'
                    ? turn.items.filter(
                        (item): item is NoticeItem => item.kind === 'notice' && item.tone === 'error',
                      )
                    : [];
                const foldableItems =
                  turn.status === 'failed'
                    ? turn.items.filter((item) => !(item.kind === 'notice' && item.tone === 'error'))
                    : turn.items;
                const showHeader =
                  isRunning ||
                  turn.status === 'failed' ||
                  turn.status === 'interrupted' ||
                  turn.items.length > 0;
                return (
                  <ReplyToContext.Provider key={turn.id} value={turn.userItem?.originSessionId ?? null}>
                  <div data-turn-id={turn.id} data-turn-status={turn.status} className="space-y-5">
                    {turn.userItem && (
                      <Row
                        item={turn.userItem}
                        isFirstOrigin={turn.userItem.key === firstOriginKey}
                        onEditMessage={onEditMessage}
                        onOpenSession={onOpenSession}
                      />
                    )}
                    {showHeader && (
                      <div className={failedErrors.length > 0 ? 'space-y-1.5' : undefined}>
                        <TurnHeader
                          status={turn.status}
                          startedAt={turn.startedAt}
                          durationMs={turn.durationMs}
                          expanded={expanded}
                          canToggle={!isRunning && foldableItems.length > 0}
                          onToggle={() => toggleTurn(expandKey)}
                        />
                        {failedErrors.map((item) => (
                          <Row key={item.key} item={item} onEditMessage={onEditMessage} onOpenSession={onOpenSession} />
                        ))}
                      </div>
                    )}
                    {!expanded && <FoldedSentMail items={turn.items} />}
                    {expanded &&
                      turn.items.map((item) => (
                        <Row key={item.key} item={item} liveSlice={turn.finalAssistantItem && item.key === turn.finalAssistantItem.key ? 'meta-only' : 'full'} onEditMessage={onEditMessage} onOpenSession={onOpenSession} />
                      ))}
                    {turn.finalAssistantItem && (
                      <Row item={turn.finalAssistantItem} liveSlice={turn.items.some((i) => i.key === turn.finalAssistantItem!.key) ? 'content-only' : 'full'} onEditMessage={onEditMessage} onOpenSession={onOpenSession} />
                    )}
                    {turn.trailingItems.map((item) => (
                      <Row key={item.key} item={item} onEditMessage={onEditMessage} onOpenSession={onOpenSession} />
                    ))}
                  </div>
                  </ReplyToContext.Provider>
                );
              })}
            </div>
            </WaitingContext.Provider>
            {bottomSpacerPx > 0 && <div style={{ height: bottomSpacerPx }} aria-hidden="true" />}
          </div>
          {retry && <RetryRow retry={retry} />}
          {onContinue && !running && endsWithErrorNotice(items) && <ContinueRow onContinue={onContinue} />}
          {activity && <ActivityLine source={activity} running={running} />}
          {!activity && running && !streamingVisible && !retry && (
            <div className="mt-5 flex items-center gap-2 text-sm text-muted">
              <span className="pulse-dot h-2 w-2 rounded-full bg-working" /> Working…
            </div>
          )}
          {footer && <div className="mt-5 space-y-3">{footer}</div>}
          </div>
        </div>
      </div>
      <TranscriptPositionRail scrollRef={scrollRef} turns={turns} hasMoreHistory={hasMoreHistory} onScrubTo={handleScrubTo} sessionKey={sessionId} />
      {showJump && (
        <button
          type="button"
          onClick={jump}
          aria-label="Jump to latest"
          className="absolute bottom-3 left-1/2 flex h-10 w-10 -translate-x-1/2 items-center justify-center rounded-full border border-border bg-surface text-muted shadow-md hover:text-fg"
        >
          <ArrowDown className="h-4 w-4" />
        </button>
      )}
    </div>
    </TranscriptSessionContext.Provider>
    </SessionStoreContext.Provider>
    </OpenSenderContext.Provider>
    </ManagerSessionContext.Provider>
  );
}

function formatMessageTime(value: unknown): string | null {
  if (typeof value !== 'number' && typeof value !== 'string') return null;
  const date = new Date(value);
  if (Number.isNaN(date.getTime())) return null;
  return date.toLocaleTimeString([], { hour: 'numeric', minute: '2-digit' });
}

const Row = memo(function Row({
  item,
  liveSlice = 'full',
  isFirstOrigin = false,
  onEditMessage,
  onOpenSession,
}: {
  item: TranscriptItem;
  liveSlice?: LiveSlice;
  isFirstOrigin?: boolean;
  onEditMessage?: (text: string) => void;
  onOpenSession?: (sessionId: string) => void;
}) {
  const access = useContext(AccessNoticesContext);
  const bots = useContext(BotDirectoryContext);
  const managerSessionId = useContext(ManagerSessionContext);
  if (item.kind === 'user') {
    const answered = access?.byMessage.get(item.key);
    if (answered) {
      return <AccessCard bot={access!.bot} request={answered} />;
    }
    if (item.originSessionId) {
      const originId = item.originSessionId;
      const time = formatMessageTime(item.createdAt) ?? undefined;
      const open = onOpenSession ? () => onOpenSession(originId) : undefined;
      const mail = botMail(item.text, originId, item.originTitle, bots, managerSessionId);
      if (mail) {
        return (
          <div className={clsx('flex flex-col', (item.delivery || item.held) && 'opacity-70')}>
            <BotMailCard mail={mail} time={time} onOpen={open} />
            <WaitingNote item={item} />
          </div>
        );
      }
      const originTitle = item.originTitle?.trim() || 'another session';
      return (
        <OriginMessageRow
          kind={isFirstOrigin ? 'task' : 'message'}
          originTitle={originTitle}
          originSessionId={originId}
          body={item.text}
          time={time}
          onOpen={open}
        />
      );
    }
    const workerFeedback = parseWorkerFeedback(item.text);
    if (workerFeedback) {
      const time = formatMessageTime(item.createdAt);
      return (
        <WorkerFeedbackCard
          feedback={workerFeedback}
          time={time}
          onOpenSession={onOpenSession ? () => onOpenSession(workerFeedback.sessionId) : undefined}
        />
      );
    }
    const scheduledPing = parseScheduledPing(item.text);
    if (scheduledPing) {
      const time = formatMessageTime(item.createdAt);
      return <ScheduledPingCard ping={scheduledPing} time={time} />;
    }
    const mailboxMessage = parseMailboxMessage(item.text);
    if (mailboxMessage) {
      return (
        <div className="flex flex-col items-end">
          <MailboxCard message={mailboxMessage} time={formatMessageTime(item.createdAt)} />
          <WaitingNote item={item} />
        </div>
      );
    }
    const { text, images, files } = splitAttachments(item.text);
    const hasBubble = images.length > 0 || files.length > 0 || Boolean(text);
    const time = formatMessageTime(item.createdAt);
    const showHoverStrip = Boolean(text) || Boolean(time);
    return (
      <div className="group/user flex flex-col items-end">
        {hasBubble && (
          <div
            className={clsx(
              'min-w-0 max-w-[80%] rounded-xl border border-chat-user-border bg-chat-user-surface text-[14.5px] leading-[1.6]',
              (images.length > 0 || files.length > 0) && !text ? 'p-2' : 'px-3.5 py-2.5',
              (item.delivery || item.held) && 'opacity-70',
            )}
          >
            {images.length > 0 && (
              <div className={clsx('flex flex-wrap justify-end gap-1.5', text && 'mb-2')}>
                {images.map((image) => (
                  <SentImage key={image.name} image={image} />
                ))}
              </div>
            )}
            {files.length > 0 && (
              <div className={clsx(text && 'mb-2')}>
                <SentFiles files={files} />
              </div>
            )}
            {text && <div className="whitespace-pre-wrap break-words">{text}</div>}
          </div>
        )}
        {showHoverStrip && (
          <div className="mt-1 flex items-center justify-end gap-1.5 text-[11px] text-faint can-hover:opacity-0 can-hover:transition-opacity can-hover:group-hover/user:opacity-100 can-hover:group-focus-within/user:opacity-100">
            {text && <CopyButton text={text} label="Copy message" />}
            {text && onEditMessage && (
              <button
                type="button"
                onClick={() => onEditMessage(text)}
                aria-label="Edit and resend"
                title="Edit and resend"
                className="inline-flex select-none items-center gap-1 rounded px-1.5 py-0.5 text-[11px] font-medium leading-4 text-faint hover:bg-raised hover:text-fg"
              >
                <Pencil className="h-3 w-3 shrink-0" aria-hidden />
                <span>Edit</span>
              </button>
            )}
            {time && <span className="tabular-nums">{time}</span>}
          </div>
        )}
        {item.via === 'telegram' && (
          <span className="mt-1 flex items-center gap-1 text-[11px] text-faint">
            <Send className="h-3 w-3" aria-hidden />
            via Telegram
          </span>
        )}
        <WaitingNote item={item} />
      </div>
    );
  }
  if (item.kind === 'assistant') return <AssistantRow item={item} liveSlice={liveSlice} />;
  return <NoticeRow item={item} />;
});

const AssistantRow = memo(function AssistantRow({ item, liveSlice = 'full' }: { item: AssistantItem; liveSlice?: LiveSlice }) {
  const store = useContext(SessionStoreContext);
  const subscribe = useCallback(
    (cb: () => void) => (store && item.streaming ? store.subscribeItem(item.key, cb) : () => {}),
    [store, item.key, item.streaming],
  );
  const getSnapshot = useCallback(() => (store && item.streaming ? store.getItem(item.key) : undefined), [store, item.key, item.streaming]);
  const liveItem = useSyncExternalStore(store && item.streaming ? subscribe : noopSubscribe, getSnapshot, () => undefined);
  const resolvedItem = useMemo(() => {
    if (!liveItem || liveItem.kind !== 'assistant') return item;
    if (liveSlice === 'meta-only') return { ...liveItem, content: '' };
    if (liveSlice === 'content-only') return { ...liveItem, thinking: null, tools: [] };
    return liveItem;
  }, [liveItem, item, liveSlice]);

  const quotaLimit = useMemo(
    () => (!resolvedItem.streaming && resolvedItem.content ? parseQuotaLimitCard(resolvedItem.content) : null),
    [resolvedItem.streaming, resolvedItem.content],
  );
  const showFooter =
    !resolvedItem.streaming &&
    !quotaLimit &&
    (Boolean(resolvedItem.content) || (resolvedItem.durationMs !== null && resolvedItem.durationMs > 0));
  const bots = useContext(BotDirectoryContext);
  const sessionId = useContext(TranscriptSessionContext);
  const toolSegments = useMemo(() => toolSegmentsWithMail(resolvedItem.tools, bots, sessionId), [resolvedItem.tools, bots, sessionId]);
  if (quotaLimit && !resolvedItem.thinking && toolSegments.length === 0) {
    return (
      <div className="group/msg min-w-0">
        <QuotaLimitCard info={quotaLimit} />
      </div>
    );
  }
  return (
    <div className="group/msg min-w-0">
      {resolvedItem.thinking && <ThinkingBlock text={resolvedItem.thinking} active={resolvedItem.streaming && !resolvedItem.thinkingDone} durationMs={resolvedItem.durationMs} />}
      {quotaLimit ? (
        <QuotaLimitCard info={quotaLimit} />
      ) : (
        resolvedItem.content && <Markdown text={resolvedItem.content} className="text-[14.5px] leading-[1.6]" />
      )}
      {toolSegments.length > 0 && (
        <div className={clsx('flex flex-col', resolvedItem.content && 'mt-2')}>
          {toolSegments.map((seg) =>
            seg.kind === 'mail' ? (
              <SentMailCard key={seg.card.callId} mail={seg.mail} startedAt={seg.card.startedAt ?? seg.card.calledAt} />
            ) : seg.kind === 'quiet-group' ? (
              <QuietToolGroup key={seg.cards[0]!.callId} cards={seg.cards} />
            ) : (
              <ToolCard key={seg.card.callId} card={seg.card} />
            ),
          )}
        </div>
      )}
      {resolvedItem.streaming && !resolvedItem.content && !resolvedItem.thinking && resolvedItem.tools.length === 0 && (
        <span className="pulse-dot inline-block h-2 w-2 rounded-full bg-working" />
      )}
      {showFooter && (
        <div className="mt-1 flex items-center gap-2 text-xs text-faint">
          {resolvedItem.durationMs !== null && resolvedItem.durationMs > 0 && <span>{formatDuration(resolvedItem.durationMs)}</span>}
          {resolvedItem.content && (
            <CopyButton
              text={resolvedItem.content}
              label="Copy message"
              className="can-hover:opacity-0 can-hover:group-hover/msg:opacity-100 can-hover:group-focus-within/msg:opacity-100 can-hover:focus-visible:opacity-100"
            />
          )}
        </div>
      )}
    </div>
  );
});

export function endsWithErrorNotice(items: TranscriptItem[]): boolean {
  const last = items[items.length - 1];
  return last?.kind === 'notice' && last.tone === 'error';
}

export function ContinueRow({ onContinue }: { onContinue: () => void }) {
  return (
    <div className="mt-1 flex justify-center">
      <button
        type="button"
        onClick={onContinue}
        className="rounded-md border border-border bg-surface px-2.5 py-1 text-xs text-muted transition-colors hover:border-fg/30 hover:text-fg"
      >
        Continue
      </button>
    </div>
  );
}

function NoticeRow({ item }: { item: NoticeItem }) {
  if (item.tone === 'error') {
    return (
      <div className="flex items-center justify-center gap-2 py-1 text-center text-xs text-danger/90">
        <AlertTriangle className="h-3.5 w-3.5 shrink-0" />
        <span className="min-w-0 whitespace-pre-wrap break-words">
          <ErrorText text={item.text} />
        </span>
      </div>
    );
  }
  if (item.tone === 'info') {
    return (
      <div className="flex items-center justify-center gap-3 py-1 text-xs text-faint">
        <span className="h-px flex-1 bg-border" />
        <span className="flex items-center gap-1.5">
          <Info className="h-3 w-3" /> {item.text}
        </span>
        <span className="h-px flex-1 bg-border" />
      </div>
    );
  }
  const Icon = item.tone === 'watchdog' ? Eye : Layers;
  return (
    <details className="group text-center">
      <summary className="inline-flex cursor-pointer list-none items-center justify-center gap-1.5 py-1 text-xs text-faint hover:text-muted">
        <Icon className="h-3.5 w-3.5" />
        <span>{item.label ?? 'Note'}</span>
        <span className="group-open:hidden">›</span>
      </summary>
      <div className="mt-1 rounded-lg border border-border bg-surface px-3 py-2.5 text-left text-xs text-muted">
        {item.markdown ? <Markdown text={item.text} /> : <p className="whitespace-pre-wrap">{item.text}</p>}
      </div>
    </details>
  );
}

function RetryRow({ retry }: { retry: RetryNotice }) {
  const [now, setNow] = useState(Date.now());
  useEffect(() => {
    const timer = setInterval(() => setNow(Date.now()), 1000);
    return () => clearInterval(timer);
  }, []);
  const remaining = Math.max(0, retry.retryInSeconds - Math.floor((now - retry.at) / 1000));
  return (
    <div className="mt-5 flex gap-2 rounded-lg border border-warn/40 bg-warn/5 px-3 py-2 text-sm">
      <RotateCw className="mt-0.5 h-4 w-4 shrink-0 text-warn" />
      <div className="min-w-0">
        <p className="font-medium">
          Provider error, retry {retry.attempt}/{retry.maxRetries}
          {remaining > 0 ? ` in ${remaining}s` : '…'}
        </p>
        <p className="break-words text-xs text-muted">{retry.error}</p>
      </div>
    </div>
  );
}
