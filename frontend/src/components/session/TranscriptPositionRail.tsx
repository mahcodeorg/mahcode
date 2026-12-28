import { clsx } from 'clsx';
import {
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
  type KeyboardEvent,
  type PointerEvent,
  type RefObject,
} from 'react';
import { splitAttachments } from '../../lib/attachments';
import type { Turn } from '../../session/turns';

export const MAX_VISIBLE_TICKS = 40;
export const SCROLLABLE_THRESHOLD_PX = 80;
export const MIN_THUMB_HEIGHT_PX = 18;
export const MAX_PREVIEW_CHARS = 44;
export const IDLE_HIDE_DELAY_MS = 1200;

export interface RailMetrics {
  scrollable: boolean;
  maxScroll: number;
  progress: number;
  thumbRatio: number;
  activeTurnIndex: number;
}

export interface TickPosition {
  turnIndex: number;
  ratio: number;
}

export interface ThumbGeometry {
  heightPx: number;
  topPx: number;
}

export interface TranscriptPositionRailProps {
  scrollRef: RefObject<HTMLDivElement | null>;
  turns: readonly Turn[];
  hasMoreHistory?: boolean;
  onScrubTo: (scrollTop: number) => void;
  sessionKey?: string | null;
}

const INITIAL_METRICS: RailMetrics = {
  scrollable: false,
  maxScroll: 0,
  progress: 1,
  thumbRatio: 1,
  activeTurnIndex: 0,
};

function clamp01(value: number): number {
  if (!Number.isFinite(value)) return 0;
  return Math.max(0, Math.min(1, value));
}

export function ratioToScrollTop(ratio: number, maxScroll: number): number {
  return Math.round(clamp01(ratio) * Math.max(0, maxScroll));
}

export function computeRailMetrics(
  scrollTop: number,
  scrollHeight: number,
  clientHeight: number,
  turnCount: number,
): RailMetrics {
  const maxScroll = Math.max(0, scrollHeight - clientHeight);
  const scrollable = maxScroll > SCROLLABLE_THRESHOLD_PX && turnCount > 1;
  const progress = maxScroll > 0 ? clamp01(scrollTop / maxScroll) : 0;
  const thumbRatio = scrollHeight > 0 ? clamp01(clientHeight / scrollHeight) : 1;
  const activeTurnIndex =
    turnCount <= 1 ? 0 : Math.min(turnCount - 1, Math.max(0, Math.round(progress * (turnCount - 1))));
  return { scrollable, maxScroll, progress, thumbRatio, activeTurnIndex };
}

export function computeTickPositions(turnCount: number, maxTicks = MAX_VISIBLE_TICKS): TickPosition[] {
  if (turnCount <= 1 || maxTicks <= 0) return [];
  const last = turnCount - 1;
  if (turnCount <= maxTicks) {
    return Array.from({ length: turnCount }, (_, i) => ({
      turnIndex: i,
      ratio: i / last,
    }));
  }
  if (maxTicks === 1) return [{ turnIndex: 0, ratio: 0 }];
  const seen = new Set<number>();
  const ticks: TickPosition[] = [];
  for (let i = 0; i < maxTicks; i++) {
    const turnIndex = Math.round((i / (maxTicks - 1)) * last);
    if (seen.has(turnIndex)) continue;
    seen.add(turnIndex);
    ticks.push({ turnIndex, ratio: turnIndex / last });
  }
  return ticks;
}

export function computeThumbGeometry(
  trackHeight: number,
  progress: number,
  thumbRatio: number,
  minThumbPx = MIN_THUMB_HEIGHT_PX,
): ThumbGeometry {
  if (trackHeight <= 0) return { heightPx: minThumbPx, topPx: 0 };
  const heightPx = Math.min(trackHeight, Math.max(minThumbPx, Math.round(trackHeight * thumbRatio)));
  const maxTop = Math.max(0, trackHeight - heightPx);
  return { heightPx, topPx: clamp01(progress) * maxTop };
}

export function formatTurnPreview(turn: Turn | undefined, maxChars = MAX_PREVIEW_CHARS): string | null {
  const raw = turn?.userItem?.text;
  if (!raw) return null;
  const { text } = splitAttachments(raw);
  const collapsed = text.replace(/\s+/g, ' ').trim();
  if (!collapsed) return null;
  if (collapsed.length <= maxChars) return collapsed;
  return `${collapsed.slice(0, Math.max(1, maxChars - 1)).trimEnd()}…`;
}

function sameMetrics(a: RailMetrics, b: RailMetrics): boolean {
  return (
    a.scrollable === b.scrollable &&
    a.maxScroll === b.maxScroll &&
    Math.abs(a.progress - b.progress) < 0.0005 &&
    Math.abs(a.thumbRatio - b.thumbRatio) < 0.0005 &&
    a.activeTurnIndex === b.activeTurnIndex
  );
}

function turnIndexForRatio(ratio: number, turnCount: number): number {
  if (turnCount <= 1) return 0;
  return Math.min(turnCount - 1, Math.max(0, Math.round(clamp01(ratio) * (turnCount - 1))));
}

export function TranscriptPositionRail({
  scrollRef,
  turns,
  hasMoreHistory = false,
  onScrubTo,
  sessionKey = null,
}: TranscriptPositionRailProps) {
  const trackRef = useRef<HTMLDivElement>(null);
  const rafRef = useRef<number | null>(null);
  const hideTimerRef = useRef<number | null>(null);
  const turnCountRef = useRef(turns.length);
  turnCountRef.current = turns.length;

  const [metrics, setMetrics] = useState<RailMetrics>(INITIAL_METRICS);
  const [trackHeight, setTrackHeight] = useState(0);
  const [isScrolling, setIsScrolling] = useState(false);
  const [hovered, setHovered] = useState(false);
  const [dragging, setDragging] = useState(false);
  const [hoverRatio, setHoverRatio] = useState<number | null>(null);

  const measureScroll = useCallback(() => {
    const el = scrollRef.current;
    if (!el) {
      setMetrics((prev) => (prev.scrollable ? INITIAL_METRICS : prev));
      return;
    }
    const next = computeRailMetrics(el.scrollTop, el.scrollHeight, el.clientHeight, turnCountRef.current);
    setMetrics((prev) => (sameMetrics(prev, next) ? prev : next));
  }, [scrollRef]);

  const scheduleMeasure = useCallback(() => {
    if (rafRef.current !== null) return;
    rafRef.current = window.requestAnimationFrame(() => {
      rafRef.current = null;
      measureScroll();
    });
  }, [measureScroll]);

  const pulseScrolling = useCallback(() => {
    setIsScrolling(true);
    if (hideTimerRef.current !== null) {
      window.clearTimeout(hideTimerRef.current);
    }
    hideTimerRef.current = window.setTimeout(() => {
      hideTimerRef.current = null;
      setIsScrolling(false);
    }, IDLE_HIDE_DELAY_MS);
  }, []);

  useEffect(() => {
    if (rafRef.current !== null) {
      window.cancelAnimationFrame(rafRef.current);
      rafRef.current = null;
    }
    if (hideTimerRef.current !== null) {
      window.clearTimeout(hideTimerRef.current);
      hideTimerRef.current = null;
    }
    setHovered(false);
    setDragging(false);
    setHoverRatio(null);
    setIsScrolling(false);
    measureScroll();
  }, [sessionKey, measureScroll]);

  useEffect(() => {
    scheduleMeasure();
  }, [turns.length, hasMoreHistory, scheduleMeasure]);

  useEffect(() => {
    const el = scrollRef.current;
    if (!el) return;
    measureScroll();

    const handleScroll = () => {
      scheduleMeasure();
      pulseScrolling();
    };
    el.addEventListener('scroll', handleScroll, { passive: true });

    const observer =
      typeof ResizeObserver !== 'undefined' ? new ResizeObserver(() => scheduleMeasure()) : null;
    observer?.observe(el);

    return () => {
      el.removeEventListener('scroll', handleScroll);
      observer?.disconnect();
    };
  }, [scrollRef, sessionKey, measureScroll, scheduleMeasure, pulseScrolling]);

  useEffect(() => {
    const track = trackRef.current;
    if (!track) return;
    const readHeight = () => {
      const h = track.getBoundingClientRect().height;
      if (h > 0) setTrackHeight(h);
    };
    readHeight();
    if (typeof ResizeObserver === 'undefined') return;
    const observer = new ResizeObserver(() => readHeight());
    observer.observe(track);
    return () => observer.disconnect();
  }, [metrics.scrollable]);

  useEffect(() => {
    return () => {
      if (rafRef.current !== null) {
        window.cancelAnimationFrame(rafRef.current);
        rafRef.current = null;
      }
      if (hideTimerRef.current !== null) {
        window.clearTimeout(hideTimerRef.current);
        hideTimerRef.current = null;
      }
    };
  }, []);

  const ratioFromClientY = useCallback((clientY: number): number => {
    const track = trackRef.current;
    if (!track) return 0;
    const rect = track.getBoundingClientRect();
    if (rect.height <= 0) return 0;
    return clamp01((clientY - rect.top) / rect.height);
  }, []);

  const scrubToRatio = useCallback(
    (ratio: number) => {
      const el = scrollRef.current;
      const clamped = clamp01(ratio);
      const maxScroll = el ? Math.max(0, el.scrollHeight - el.clientHeight) : metrics.maxScroll;
      const targetTop = ratioToScrollTop(clamped, maxScroll);
      onScrubTo(targetTop);
      if (el) {
        setMetrics(computeRailMetrics(el.scrollTop, el.scrollHeight, el.clientHeight, turns.length));
      } else {
        setMetrics((prev) => ({
          ...prev,
          progress: clamped,
          activeTurnIndex: turnIndexForRatio(clamped, turns.length),
        }));
      }
      pulseScrolling();
    },
    [scrollRef, metrics.maxScroll, onScrubTo, turns.length, pulseScrolling],
  );

  const handlePointerDown = (e: PointerEvent<HTMLDivElement>) => {
    if (e.button !== 0) return;
    e.preventDefault();
    try {
      e.currentTarget.setPointerCapture?.(e.pointerId);
    } catch {
      // Synthetic pointer events or detached targets may throw NotFoundError/InvalidStateError.
    }
    const ratio = ratioFromClientY(e.clientY);
    setDragging(true);
    setHoverRatio(ratio);
    scrubToRatio(ratio);
  };

  const handlePointerMove = (e: PointerEvent<HTMLDivElement>) => {
    const ratio = ratioFromClientY(e.clientY);
    setHoverRatio(ratio);
    if (dragging) {
      scrubToRatio(ratio);
    }
  };

  const handlePointerEnd = (e: PointerEvent<HTMLDivElement>) => {
    try {
      if (e.currentTarget.hasPointerCapture?.(e.pointerId)) {
        e.currentTarget.releasePointerCapture(e.pointerId);
      }
    } catch {
      // Ignore release errors for synthetic pointer events or detached targets.
    }
    setDragging(false);
  };

  const handleKeyDown = (e: KeyboardEvent<HTMLDivElement>) => {
    const last = Math.max(0, turns.length - 1);
    if (last <= 0) return;
    let targetRatio: number | null = null;
    if (e.key === 'ArrowUp') {
      targetRatio = Math.max(0, metrics.activeTurnIndex - 1) / last;
    } else if (e.key === 'ArrowDown') {
      targetRatio = Math.min(last, metrics.activeTurnIndex + 1) / last;
    } else if (e.key === 'Home') {
      targetRatio = 0;
    } else if (e.key === 'End') {
      targetRatio = 1;
    }
    if (targetRatio === null) return;
    e.preventDefault();
    setHoverRatio(null);
    scrubToRatio(targetRatio);
  };

  const ticks = useMemo(() => computeTickPositions(turns.length), [turns.length]);

  if (!metrics.scrollable) return null;

  const active = isScrolling || hovered || dragging;
  const thumb = computeThumbGeometry(trackHeight, metrics.progress, metrics.thumbRatio);
  const thumbPercent = clamp01(metrics.progress) * 100;
  const tooltipRatio = dragging
    ? metrics.progress
    : hoverRatio !== null
      ? hoverRatio
      : metrics.progress;
  const displayTurnIndex = turnIndexForRatio(tooltipRatio, turns.length);
  const previewText = formatTurnPreview(turns[displayTurnIndex]);
  const showEarlierHint = hasMoreHistory && displayTurnIndex <= 1;

  const activeTickIndex = ticks.reduce((bestIdx, tick, idx) => {
    const bestDist = Math.abs(ticks[bestIdx]!.turnIndex - displayTurnIndex);
    const curDist = Math.abs(tick.turnIndex - displayTurnIndex);
    return curDist < bestDist ? idx : bestIdx;
  }, 0);

  return (
    <div
      data-testid="transcript-position-rail"
      className={clsx(
        'group/rail absolute left-1 top-1/2 z-10 hidden h-[min(56%,22rem)] min-h-[7rem] -translate-y-1/2 select-none flex-col items-center transition-opacity duration-300 sm:left-1 sm:flex',
        active ? 'opacity-100' : 'opacity-35',
      )}
    >
      {hasMoreHistory && (
        <div
          data-testid="rail-earlier-indicator"
          aria-hidden="true"
          className="mb-1.5 flex flex-col items-center gap-[2px]"
        >
          <span className="h-0.5 w-0.5 rounded-full bg-muted/40" />
          <span className="h-0.5 w-0.5 rounded-full bg-muted/60" />
          <span className="h-0.5 w-0.5 rounded-full bg-muted/80" />
        </div>
      )}
      <div
        role="slider"
        tabIndex={0}
        aria-orientation="vertical"
        aria-label="Transcript position"
        aria-valuemin={1}
        aria-valuemax={turns.length}
        aria-valuenow={metrics.activeTurnIndex + 1}
        onPointerEnter={() => setHovered(true)}
        onPointerLeave={() => {
          setHovered(false);
          if (!dragging) setHoverRatio(null);
        }}
        onPointerDown={handlePointerDown}
        onPointerMove={handlePointerMove}
        onPointerUp={handlePointerEnd}
        onPointerCancel={handlePointerEnd}
        onKeyDown={handleKeyDown}
        className="relative flex w-6 flex-1 cursor-pointer touch-none items-stretch justify-center rounded-full focus-visible:outline-none focus-visible:ring-1 focus-visible:ring-accent"
      >
        <div ref={trackRef} className="relative flex h-full w-full justify-center">
          <div
            aria-hidden="true"
            className={clsx(
              'h-full rounded-full bg-border/50 transition-[width,background-color] duration-150',
              dragging ? 'w-[4px] bg-border/80' : 'w-[3px] group-hover/rail:w-[4px]',
            )}
          />
          {ticks.map((tick, idx) => {
            const isHighlighted = idx === activeTickIndex;
            return (
              <span
                key={tick.turnIndex}
                aria-hidden="true"
                style={{ top: `${tick.ratio * 100}%` }}
                className={clsx(
                  'pointer-events-none absolute -translate-y-1/2 rounded-full transition-[width,background-color] duration-150',
                  isHighlighted
                    ? 'h-[2px] w-2.5 bg-accent/80'
                    : 'h-[1.5px] w-1.5 bg-muted/40',
                )}
              />
            );
          })}
          <div
            aria-hidden="true"
            data-testid="rail-thumb"
            style={
              trackHeight > 0
                ? { height: `${thumb.heightPx}px`, top: `${thumb.topPx}px` }
                : {
                    height: `${Math.min(100, Math.round(metrics.thumbRatio * 100))}%`,
                    minHeight: `${MIN_THUMB_HEIGHT_PX}px`,
                    maxHeight: '100%',
                    top: `${thumbPercent}%`,
                    transform: `translateY(-${thumbPercent}%)`,
                  }
            }
            className={clsx(
              'pointer-events-none absolute rounded-full transition-[width,background-color] duration-150',
              dragging
                ? 'w-[5px] bg-accent'
                : 'w-[4px] bg-accent/70 group-hover/rail:w-[5px] group-hover/rail:bg-accent',
            )}
          />
        </div>
        {(hovered || dragging) && (
          <div
            data-testid="rail-tooltip"
            style={{ top: `${clamp01(tooltipRatio) * 100}%` }}
            className="pointer-events-none absolute left-full ml-2 -translate-y-1/2 whitespace-nowrap rounded-lg border border-border bg-raised/95 px-2.5 py-1.5 text-xs shadow-floating backdrop-blur-sm"
          >
            <div className="flex items-center gap-1.5 tabular-nums">
              <span className="font-medium text-fg">
                Turn {displayTurnIndex + 1} / {turns.length}
              </span>
              {showEarlierHint && <span className="text-[11px] text-faint">· earlier</span>}
            </div>
            {previewText && (
              <div className="mt-0.5 max-w-[18rem] truncate text-[11px] text-muted">
                {previewText}
              </div>
            )}
          </div>
        )}
      </div>
    </div>
  );
}
