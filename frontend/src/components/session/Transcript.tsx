import { clsx } from 'clsx';
import { AlertTriangle, ArrowDown, Clock, Eye, Info, Layers, Pencil, RotateCw } from 'lucide-react';
import { memo, useEffect, useLayoutEffect, useMemo, useRef, useState, type ReactNode } from 'react';
import { splitAttachments } from '../../lib/attachments';
import { formatDuration } from '../../lib/format';
import type { ActivitySource } from '../../session/activity';
import type { AssistantItem, NoticeItem, RetryNotice, TranscriptItem } from '../../session/state';
import { projectTurns } from '../../session/turns';
import { Spinner } from '../ui/primitives';
import { CopyButton } from '../ui/CopyButton';
import { ActivityLine } from './ActivityLine';
import { SentImage } from './Attachments';
import { TranscriptSessionContext } from './ImagePreviews';
import { Markdown } from './Markdown';
import { ThinkingBlock } from './ThinkingBlock';
import { ToolCard } from './ToolCard';
import { TurnHeader } from './TurnHeader';
import { OriginMessageRow } from './timeline/TimelineRow';
import { groupToolCards, QuietToolGroup } from './tools/QuietToolGroup';
import { MahcodeLogo } from '../ui/MahcodeLogo';
import { shouldAutoFill, shouldTrim } from './transcriptPaging';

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
}) {
  const scrollRef = useRef<HTMLDivElement>(null);
  const stickRef = useRef(true);
  const [showJump, setShowJump] = useState(false);
  const prevFirstKeyRef = useRef<string | null>(null);
  const prevScrollRef = useRef<{ scrollHeight: number; scrollTop: number }>({ scrollHeight: 0, scrollTop: 0 });
  const scrollbarWidthRef = useRef(0);
  const [expandedTurns, setExpandedTurns] = useState<Record<string, boolean>>({});

  useEffect(() => {
    setExpandedTurns({});
  }, [sessionId]);

  const toggleTurn = (id: string) => {
    setExpandedTurns((prev) => ({ ...prev, [id]: !prev[id] }));
  };

  const turns = useMemo(
    () => projectTurns(items, { running, turnStartedAt: activity?.turnStartedAt ?? null }),
    [items, running, activity?.turnStartedAt],
  );

  const firstOriginKey = useMemo(() => {
    for (const item of items) {
      if (item.kind === 'user' && item.originSessionId) return item.key;
    }
    return null;
  }, [items]);

  const autoFillHeightRef = useRef(-1);
  useEffect(() => {
    autoFillHeightRef.current = -1;
  }, [sessionId]);
  const onLoadMoreRef = useRef(onLoadMore);
  onLoadMoreRef.current = onLoadMore;
  const onScrollbarWidthRef = useRef(onScrollbarWidth);
  onScrollbarWidthRef.current = onScrollbarWidth;

  const onScroll = () => {
    const el = scrollRef.current;
    if (!el) return;
    prevScrollRef.current = { scrollHeight: el.scrollHeight, scrollTop: el.scrollTop };
    const nearBottom = el.scrollHeight - el.scrollTop - el.clientHeight < 96;
    stickRef.current = nearBottom;
    setShowJump(!nearBottom);
    if (el.scrollTop < 240 && hasMoreHistory && !loadingOlder) {
      onLoadMore?.();
    } else if (
      shouldTrim({
        nearBottom,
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
    const firstKey = items[0]?.key ?? null;
    if (stickRef.current) {
      el.scrollTop = el.scrollHeight;
    } else if (prevFirstKeyRef.current && firstKey && firstKey !== prevFirstKeyRef.current) {
      // Preserve viewport anchor seamlessly when older messages are prepended or trimmed.
      const delta = el.scrollHeight - prevScrollRef.current.scrollHeight;
      el.scrollTop = Math.max(0, prevScrollRef.current.scrollTop + delta);
    }
    prevFirstKeyRef.current = firstKey;
    prevScrollRef.current = { scrollHeight: el.scrollHeight, scrollTop: el.scrollTop };
    const sbw = Math.max(0, el.offsetWidth - el.clientWidth);
    if (sbw !== scrollbarWidthRef.current) {
      scrollbarWidthRef.current = sbw;
      onScrollbarWidthRef.current?.(sbw);
    }
    if (
      shouldAutoFill({
        loaded,
        hasMoreHistory,
        loadingOlder,
        scrollHeight: el.scrollHeight,
        clientHeight: el.clientHeight,
        lastRequestedHeight: autoFillHeightRef.current,
      })
    ) {
      autoFillHeightRef.current = el.scrollHeight;
      onLoadMoreRef.current?.();
    }
  }, [items, running, retry, loaded, hasMoreHistory, loadingOlder]);

  // Keep pinned to the bottom when the viewport shrinks (on-screen keyboard).
  useEffect(() => {
    const el = scrollRef.current;
    if (!el || typeof ResizeObserver === 'undefined') return;
    const observer = new ResizeObserver(() => {
      if (stickRef.current) el.scrollTop = el.scrollHeight;
      const sbw = Math.max(0, el.offsetWidth - el.clientWidth);
      if (sbw !== scrollbarWidthRef.current) {
        scrollbarWidthRef.current = sbw;
        onScrollbarWidth?.(sbw);
      }
    });
    observer.observe(el);
    return () => observer.disconnect();
  }, []);

  const jump = () => {
    const el = scrollRef.current;
    if (!el) return;
    stickRef.current = true;
    el.scrollTo({ top: el.scrollHeight, behavior: 'smooth' });
  };

  const last = items[items.length - 1];
  const streamingVisible = last?.kind === 'assistant' && last.streaming;

  return (
    <TranscriptSessionContext.Provider value={sessionId}>
    <div className="relative min-h-0 flex-1">
      <div ref={scrollRef} onScroll={onScroll} className="scroll-thin h-full overflow-y-auto overscroll-contain [overflow-anchor:none]" style={insetRight ? { paddingRight: insetRight } : undefined}>
        <div className={clsx('px-4 py-6 sm:px-8', loaded && items.length === 0 && !running && 'flex min-h-full flex-col justify-center')}>
          <div className="mx-auto w-full max-w-[46rem]">
          {(loadingOlder || hasMoreHistory) && items.length > 0 && (
            <div className="mb-4 flex justify-center text-xs text-muted">
              {loadingOlder ? (
                <span className="flex items-center gap-2">
                  <Spinner className="h-3.5 w-3.5" /> Loading earlier messages…
                </span>
              ) : (
                <span>Scroll up to load earlier messages</span>
              )}
            </div>
          )}
          {!loaded && items.length === 0 && (
            <div className="flex justify-center py-10 text-muted">
              <Spinner className="h-5 w-5" />
            </div>
          )}
          {loaded && items.length === 0 && !running && (
            <div className="mahcode-hero-enter flex flex-col items-center justify-center py-10 text-center">
              <MahcodeLogo size={58} className="mb-5" />
              <p className="text-lg font-medium tracking-tight text-fg">Ready when you are</p>
              <p className="mt-1.5 max-w-sm text-sm text-muted">{emptyText}</p>
              <div className="mt-5 flex flex-wrap items-center justify-center gap-2 text-xs text-faint">
                <span className="rounded-md border border-border bg-surface px-2 py-1 font-mono">@ file</span>
                <span className="rounded-md border border-border bg-surface px-2 py-1 font-mono">/ command</span>
              </div>
            </div>
          )}
          <div className="space-y-5">
            {turns.map((turn) => {
              const isRunning = turn.status === 'running';
              const expanded = isRunning || Boolean(expandedTurns[turn.id]);
              const showHeader =
                isRunning ||
                turn.status === 'failed' ||
                turn.status === 'interrupted' ||
                turn.items.length > 0;
              return (
                <div key={turn.id} data-turn-id={turn.id} data-turn-status={turn.status} className="space-y-5">
                  {turn.userItem && (
                    <Row
                      item={turn.userItem}
                      isFirstOrigin={turn.userItem.key === firstOriginKey}
                      onEditMessage={onEditMessage}
                      onOpenSession={onOpenSession}
                    />
                  )}
                  {showHeader && (
                    <TurnHeader
                      status={turn.status}
                      startedAt={turn.startedAt}
                      durationMs={turn.durationMs}
                      expanded={expanded}
                      canToggle={!isRunning && turn.items.length > 0}
                      onToggle={() => toggleTurn(turn.id)}
                    />
                  )}
                  {expanded && turn.items.map((item) => <Row key={item.key} item={item} onEditMessage={onEditMessage} onOpenSession={onOpenSession} />)}
                  {turn.finalAssistantItem && <Row item={turn.finalAssistantItem} onEditMessage={onEditMessage} onOpenSession={onOpenSession} />}
                </div>
              );
            })}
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
  isFirstOrigin = false,
  onEditMessage,
  onOpenSession,
}: {
  item: TranscriptItem;
  isFirstOrigin?: boolean;
  onEditMessage?: (text: string) => void;
  onOpenSession?: (sessionId: string) => void;
}) {
  if (item.kind === 'user') {
    if (item.originSessionId) {
      const originId = item.originSessionId;
      const originTitle = item.originTitle?.trim() || 'another session';
      const time = formatMessageTime(item.createdAt) ?? undefined;
      return (
        <OriginMessageRow
          kind={isFirstOrigin ? 'task' : 'message'}
          originTitle={originTitle}
          originSessionId={originId}
          body={item.text}
          time={time}
          onOpen={onOpenSession ? () => onOpenSession(originId) : undefined}
        />
      );
    }
    const { text, images } = splitAttachments(item.text);
    const hasBubble = images.length > 0 || Boolean(text);
    const time = formatMessageTime(item.createdAt);
    const showHoverStrip = Boolean(text) || Boolean(time);
    return (
      <div className="group/user flex flex-col items-end">
        {hasBubble && (
          <div
            className={clsx(
              'min-w-0 max-w-[80%] rounded-xl border border-chat-user-border bg-chat-user-surface text-[14.5px] leading-[1.6]',
              images.length > 0 && !text ? 'p-2' : 'px-3.5 py-2.5',
              item.delivery && 'opacity-70',
            )}
          >
            {images.length > 0 && (
              <div className={clsx('flex flex-wrap justify-end gap-1.5', text && 'mb-2')}>
                {images.map((image) => (
                  <SentImage key={image.name} image={image} />
                ))}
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
        {item.delivery && (
          <span className="mt-1 flex items-center gap-1 text-xs text-faint">
            <Clock className="h-3 w-3" />
            {item.delivery === 'sending' ? 'Sending' : item.delivery === 'steering' ? 'Steering current turn' : 'Queued'}
          </span>
        )}
      </div>
    );
  }
  if (item.kind === 'assistant') return <AssistantRow item={item} />;
  return <NoticeRow item={item} />;
});

const AssistantRow = memo(function AssistantRow({ item }: { item: AssistantItem }) {
  const showFooter = !item.streaming && (Boolean(item.content) || (item.durationMs !== null && item.durationMs > 0));
  const toolSegments = useMemo(() => groupToolCards(item.tools), [item.tools]);
  return (
    <div className="group/msg min-w-0">
      {item.thinking && (
        <ThinkingBlock text={item.thinking} active={item.streaming && !item.thinkingDone} durationMs={item.durationMs} />
      )}
      {item.content && <Markdown text={item.content} className="text-[14.5px] leading-[1.6]" />}
      {toolSegments.length > 0 && (
        <div className={clsx('flex flex-col', item.content && 'mt-2')}>
          {toolSegments.map((seg) =>
            seg.kind === 'quiet-group' ? (
              <QuietToolGroup key={seg.cards[0]!.callId} cards={seg.cards} />
            ) : (
              <ToolCard key={seg.card.callId} card={seg.card} />
            ),
          )}
        </div>
      )}
      {item.streaming && !item.content && !item.thinking && item.tools.length === 0 && (
        <span className="pulse-dot inline-block h-2 w-2 rounded-full bg-working" />
      )}
      {showFooter && (
        <div className="mt-1 flex items-center gap-2 text-xs text-faint">
          {item.durationMs !== null && item.durationMs > 0 && <span>{formatDuration(item.durationMs)}</span>}
          {item.content && (
            <CopyButton
              text={item.content}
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
        <span className="min-w-0 whitespace-pre-wrap break-words">{item.text}</span>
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
