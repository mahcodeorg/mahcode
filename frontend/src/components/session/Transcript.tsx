import { clsx } from 'clsx';
import { AccessCard } from '../bots/access/AccessCard';
import { AccessNoticesContext } from '../bots/access/accessNotices';
import { AlertTriangle, ArrowDown, Eye, Info, Layers, Pencil, RotateCw, Send } from 'lucide-react';
import { memo, useCallback, useContext, useEffect, useMemo, useRef, useState, useSyncExternalStore, type ReactNode } from 'react';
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
import { OriginMessageCard } from './OriginMessageCard';
import { QuotaLimitCard } from './QuotaLimitCard';
import { ScheduledPingCard } from './ScheduledPingCard';
import { SessionStoreContext } from './sessionStoreContext';
import { ThinkingBlock } from './ThinkingBlock';
import { ToolCard } from './ToolCard';
import { TurnHeader } from './TurnHeader';
import { WorkerFeedbackCard } from './WorkerFeedbackCard';
import { BotDirectoryContext } from '../bots/botDirectory';
import { BotMailCard } from './timeline/BotMailCard';
import { FoldedSentMail, OpenSenderContext, ReplyToContext, SentMailCard } from './timeline/SentMailCard';
import { toolSegmentsWithMail } from './timeline/mailSegments';
import { botMail, ManagerSessionContext } from './timeline/botMail';
import { QuietToolGroup } from './tools/QuietToolGroup';
import { SessionEmptyState } from './SessionEmptyState';
import { TranscriptPositionRail } from './TranscriptPositionRail';
import { useTranscriptScroll } from './useTranscriptScroll';
import { stableTurnKeys } from './turnKeys';
import { ErrorText } from '../ui/ErrorText';

export { SessionStoreContext };

type LiveSlice = 'full' | 'meta-only' | 'content-only';

const noopSubscribe = () => () => {};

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
  onOpenCompaction,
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
  /** Opens the live compaction inspector when clicking the bottom compacting status line. */
  onOpenCompaction?: () => void;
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
  const [expandedTurns, setExpandedTurns] = useState<Record<string, boolean>>({});
  const turns = useMemo(
    // While a switch summary is written nothing works on the last turn.
    () => projectTurns(items, { running: running && !summarizing, turnStartedAt: activity?.turnStartedAt ?? null }),
    [items, running, summarizing, activity?.turnStartedAt],
  );
  const knownKeysRef = useRef<ReadonlyMap<string, string>>(new Map());
  const turnIds = useMemo(() => {
    const { keys, known } = stableTurnKeys(turns, knownKeysRef.current);
    knownKeysRef.current = known;
    return keys;
  }, [turns]);
  const scroll = useTranscriptScroll({ items, turns, turnIds, sessionId, running, retry, loaded, hasMoreHistory, loadingOlder, onLoadMore, onTrimToLatest, onScrollbarWidth });
  const { scrollRef, listWrapRef, listRef, showJump, visibleTurns, startIndex, topSpacerPx, bottomSpacerPx, jump, handleScrubTo, handleLoadMoreClick } = scroll;
  useEffect(() => setExpandedTurns({}), [sessionId]);

  const turnIdsRef = useRef(turnIds);
  turnIdsRef.current = turnIds;

  const toggleTurn = (expandKey: string) => {
    setExpandedTurns((prev) => ({ ...prev, [expandKey]: !prev[expandKey] }));
  };

  const firstOriginKey = useMemo(() => {
    for (const item of items) {
      if (item.kind === 'user' && item.originSessionId) return item.key;
    }
    return null;
  }, [items]);

  const last = items[items.length - 1];
  const streamingVisible = last?.kind === 'assistant' && last.streaming;

  return (
    <ManagerSessionContext.Provider value={managerSessionId}>
    <OpenSenderContext.Provider value={onOpenSession}>
    <SessionStoreContext.Provider value={sessionStore}>
    <TranscriptSessionContext.Provider value={sessionId}>
    <div className="relative min-h-0 flex-1">
      <div ref={scrollRef} onScroll={scroll.onScroll} onWheel={scroll.onWheel} className="scroll-thin h-full overflow-y-auto overscroll-contain [overflow-anchor:none]" style={insetRight ? { paddingRight: insetRight } : undefined}>
        <div className={clsx('px-4 py-6 sm:px-8', loaded && items.length === 0 && !running && 'flex min-h-full flex-col justify-center')}>
          <div className={clsx('mx-auto w-full', bot && loaded && items.length === 0 && !running ? 'max-w-[50rem]' : 'max-w-[46rem]')}>
          {(loadingOlder || hasMoreHistory) && items.length > 0 && (
            // In the top padding and out of the flow: swapping or removing it moves nothing.
            <div className="relative">
              <div className="absolute inset-x-0 -top-5 flex h-5 items-center justify-center text-xs text-muted">
                {loadingOlder ? (
                  <span className="flex items-center gap-2">
                    <Spinner className="h-3.5 w-3.5" /> Loading earlier messages…
                  </span>
                ) : (
                  <button
                    type="button"
                    onClick={handleLoadMoreClick}
                    className="rounded-md px-2.5 py-0.5 text-xs text-muted transition-colors hover:bg-raised hover:text-fg focus-visible:outline-none focus-visible:ring-1 focus-visible:ring-accent"
                  >
                    Load earlier messages
                  </button>
                )}
              </div>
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
              {visibleTurns.map((turn, index) => {
                const turnKey = turnIds[startIndex + index]!;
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
                  <ReplyToContext.Provider key={turnKey} value={turn.userItem?.originSessionId ?? null}>
                  <div data-turn-id={turnKey} data-turn-status={turn.status} className="space-y-5">
                    {turn.userItem && (
                      <Row
                        item={turn.userItem}
                        isFirstOrigin={turn.userItem.key === firstOriginKey}
                        onEditMessage={onEditMessage}
                        onOpenSession={onOpenSession}
                      />
                    )}
                    {showHeader && (
                      <div data-scroll-skip className={failedErrors.length > 0 ? 'space-y-1.5' : undefined}>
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
          {activity && <ActivityLine source={activity} running={running} onOpenCompaction={onOpenCompaction} />}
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
    if (item.originSessionId || item.via === 'automation') {
      const originId = item.originSessionId;
      const time = formatMessageTime(item.createdAt) ?? undefined;
      const open = originId && onOpenSession ? () => onOpenSession(originId) : undefined;
      if (originId) {
        const mail = botMail(item.text, originId, item.originTitle, bots, managerSessionId);
        if (mail) {
          return (
            <div className={clsx('flex flex-col', (item.delivery || item.held) && 'opacity-70')}>
              <BotMailCard mail={mail} time={time} onOpen={open} />
              <WaitingNote item={item} />
            </div>
          );
        }
      }
      const isAutomation = item.via === 'automation';
      const originTitle = item.originTitle?.trim() || (isAutomation ? 'Automation' : 'another session');
      return (
        <div className={clsx('flex flex-col', (item.delivery || item.held) && 'opacity-70')}>
          <OriginMessageCard
            kind={isFirstOrigin ? 'task' : 'message'}
            badge={isAutomation && !item.originTitle?.trim() ? 'Automation' : undefined}
            originTitle={originTitle}
            originSessionId={originId}
            body={item.text}
            time={time}
            onOpen={open}
          />
          <WaitingNote item={item} />
        </div>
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
