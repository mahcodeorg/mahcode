import { clsx } from 'clsx';
import { Check, ChevronDown, ChevronRight, Copy, TriangleAlert } from 'lucide-react';
import { useCallback, useEffect, useRef, useState } from 'react';
import type { ApiClient } from '../../../api/http';
import type { CompactionLiveSnapshot, SystemEvent } from '../../../api/types';
import type { MahcodeSocket } from '../../../api/ws';
import { formatDuration, retryText, WAITING_FOR_SLOT } from '../../../lib/format';
import { Segmented } from '../../ui/Segmented';
import { Sheet } from '../../ui/Sheet';
import { Button, Spinner } from '../../ui/primitives';
import { useNow } from '../tools/SubagentRow';
import { CompactionReadingTab } from './CompactionReadingTab';
import {
  STAGE_BADGE,
  STATUS_BADGE,
  applyCompactionEvent,
  approxKChars,
  isCompactionEvent,
  mergeLiveSnapshot,
} from './compactionLiveState';

type Tab = 'live' | 'reading';
type CopyState = 'idle' | 'copied' | 'failed';

function useAutoScroll(text: string, active: boolean, visible: boolean) {
  const ref = useRef<HTMLDivElement>(null);
  const pinnedRef = useRef(true);

  const onScroll = () => {
    const el = ref.current;
    if (!el) return;
    pinnedRef.current = el.scrollHeight - el.scrollTop - el.clientHeight < 48;
  };

  useEffect(() => {
    if (!visible || !pinnedRef.current) return;
    const el = ref.current;
    if (el) el.scrollTop = el.scrollHeight;
  }, [text, active, visible]);

  return { ref, onScroll };
}

export function CompactionLiveModal({
  api,
  socket,
  sessionId,
  onClose,
}: {
  api: ApiClient;
  socket?: MahcodeSocket;
  sessionId: string;
  onClose: () => void;
}) {
  const [live, setLive] = useState<CompactionLiveSnapshot | null>(null);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [tab, setTab] = useState<Tab>('live');
  const [thinkingOpen, setThinkingOpen] = useState(false);
  const [prevOpen, setPrevOpen] = useState(false);
  const [copyState, setCopyState] = useState<CopyState>('idle');

  const fetchedRef = useRef(false);
  const bufferedRef = useRef<SystemEvent[]>([]);
  const mountedRef = useRef(true);
  const sessionSeqRef = useRef(0);
  const thinkingTouchedRef = useRef(false);
  const copyTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);
  const anchorRef = useRef<{ startedAtMs: number; seq: number; receivedAt: number; elapsedMs: number } | null>(null);

  const recordAnchor = useCallback((snap: CompactionLiveSnapshot | null) => {
    if (!snap) return;
    const seq = snap.seq ?? 0;
    const cur = anchorRef.current;
    if (!cur || snap.started_at_ms > cur.startedAtMs || (snap.started_at_ms === cur.startedAtMs && seq >= cur.seq)) {
      anchorRef.current = {
        startedAtMs: snap.started_at_ms,
        seq,
        receivedAt: Date.now(),
        elapsedMs: snap.elapsed_ms,
      };
    }
  }, []);

  const refreshLive = useCallback(() => {
    const seq = sessionSeqRef.current;
    api
      .getCompactionLive(sessionId)
      .then((res) => {
        if (!mountedRef.current || seq !== sessionSeqRef.current) return;
        recordAnchor(res.live);
        setLive((prev) => mergeLiveSnapshot(prev, res.live));
      })
      .catch(() => {
        /* transient refetch failure keeps current live state */
      });
  }, [api, sessionId, recordAnchor]);

  useEffect(() => {
    const seq = ++sessionSeqRef.current;
    mountedRef.current = true;
    fetchedRef.current = false;
    bufferedRef.current = [];
    anchorRef.current = null;
    thinkingTouchedRef.current = false;
    setLive(null);
    setTab('live');
    setThinkingOpen(false);
    setPrevOpen(false);
    setLoading(true);
    setError(null);

    api
      .getCompactionLive(sessionId)
      .then((res) => {
        if (!mountedRef.current || seq !== sessionSeqRef.current) return;
        let next = res.live;
        recordAnchor(next);
        const buffered = bufferedRef.current;
        bufferedRef.current = [];
        const hasDelta = buffered.some((ev) => ev.type === 'session_summary_progress');
        if (next?.active && buffered.length > 0) {
          const serverEmpty = next.output_chars === 0 && next.thinking_chars === 0;
          for (const ev of buffered) {
            if (ev.type === 'session_summary_progress' && !serverEmpty) continue;
            next = applyCompactionEvent(next, ev, sessionId);
          }
        }
        fetchedRef.current = true;
        setLive(next);
        setLoading(false);
        if (hasDelta && next?.active && (next.output_chars > 0 || next.thinking_chars > 0)) {
          refreshLive();
        }
      })
      .catch((err: Error) => {
        if (!mountedRef.current || seq !== sessionSeqRef.current) return;
        fetchedRef.current = true;
        bufferedRef.current = [];
        setError(err.message || 'Could not load compaction status');
        setLoading(false);
      });

    if (!socket) {
      return () => {
        sessionSeqRef.current += 1;
        mountedRef.current = false;
      };
    }
    const off = socket.onMessage((message) => {
      if (message.kind !== 'event' || !isCompactionEvent(message, sessionId)) return;
      if (!fetchedRef.current) {
        bufferedRef.current.push(message);
        return;
      }
      setLive((prev) => applyCompactionEvent(prev, message, sessionId));
      if (message.type === 'utility_retry' && message.discard_preview) {
        refreshLive();
      }
    });
    return () => {
      sessionSeqRef.current += 1;
      mountedRef.current = false;
      off();
    };
  }, [api, socket, sessionId, recordAnchor, refreshLive]);

  // Quality-guard retries suppress SessionSummaryProgress to preserve the
  // existing card contract; poll lightly while attempt > 1 is active so pass 2
  // thinking and writing still stream live into this modal.
  useEffect(() => {
    if (!live?.active || live.attempt <= 1) return;
    const timer = setInterval(refreshLive, 750);
    return () => clearInterval(timer);
  }, [live?.active, live?.attempt, refreshLive]);

  useEffect(() => {
    if (!thinkingTouchedRef.current && live?.stage === 'thinking') {
      setThinkingOpen(true);
    }
  }, [live?.stage]);

  useEffect(() => {
    return () => {
      if (copyTimerRef.current !== null) clearTimeout(copyTimerRef.current);
    };
  }, []);

  const now = useNow(Boolean(live?.active));
  const anchor = anchorRef.current;
  const elapsedMs = live
    ? live.active && anchor && anchor.startedAtMs === live.started_at_ms
      ? anchor.elapsedMs + Math.max(0, now - anchor.receivedAt)
      : live.elapsed_ms
    : 0;

  const thinkingScroll = useAutoScroll(
    live?.thinking_text ?? '',
    Boolean(live?.active),
    tab === 'live' && thinkingOpen,
  );
  const outputScroll = useAutoScroll(
    live?.output_text ?? '',
    Boolean(live?.active),
    tab === 'live',
  );

  const handleCopy = async () => {
    if (!live?.output_text) return;
    if (copyTimerRef.current !== null) clearTimeout(copyTimerRef.current);
    try {
      await navigator.clipboard.writeText(live.output_text);
      setCopyState('copied');
    } catch {
      setCopyState('failed');
    }
    copyTimerRef.current = setTimeout(() => {
      copyTimerRef.current = null;
      setCopyState('idle');
    }, 1800);
  };

  const readingCount = live?.input?.older_message_count;
  const tabs: { id: Tab; label: string }[] = [
    { id: 'live', label: 'Live' },
    { id: 'reading', label: readingCount !== undefined ? `Reading (${readingCount})` : 'Reading' },
  ];

  return (
    <Sheet title="Live compaction" onClose={onClose} size="lg">
      <div className="min-h-[40dvh] space-y-3 pb-[var(--safe-bottom)]">
        {loading ? (
          <p className="flex items-center gap-2 text-sm text-muted">
            <Spinner /> Loading compaction details…
          </p>
        ) : error ? (
          <div role="alert" className="rounded-lg border border-danger/40 bg-danger/10 px-3 py-2 text-xs text-danger">
            {error}
          </div>
        ) : !live ? (
          <p className="text-sm text-muted">No active or recent compaction found for this session.</p>
        ) : (
          <>
            <MetadataStrip live={live} elapsedMs={elapsedMs} />

            {live.queued ? (
              <p className="rounded-lg border border-warn/40 bg-warn/10 px-3 py-2 text-xs text-warn">
                {WAITING_FOR_SLOT}
              </p>
            ) : live.retry ? (
              <p className="rounded-lg border border-warn/40 bg-warn/10 px-3 py-2 text-xs text-warn">
                {retryText(live.retry)}
              </p>
            ) : null}

            {live.quality_retry_reason ? (
              <p className="rounded-lg border border-accent/30 bg-accent/10 px-3 py-2 text-xs text-fg">
                Quality retry (attempt {live.attempt}): {live.quality_retry_reason}
              </p>
            ) : null}

            {live.status === 'failed' && live.error ? (
              <p
                role="alert"
                className="flex items-start gap-2 rounded-lg border border-danger/40 bg-danger/10 px-3 py-2 text-xs text-danger"
              >
                <TriangleAlert className="mt-0.5 h-3.5 w-3.5 shrink-0" aria-hidden />
                <span className="break-words">{live.error}</span>
              </p>
            ) : null}

            <Segmented label="Compaction view" options={tabs} value={tab} onChange={setTab} />

            {tab === 'live' ? (
              <div className="space-y-3">
                {live.thinking_chars > 0 || live.stage === 'thinking' ? (
                  <section className="rounded-lg border border-border bg-bg/50">
                    <button
                      type="button"
                      onClick={() => {
                        thinkingTouchedRef.current = true;
                        setThinkingOpen((v) => !v);
                      }}
                      className="flex w-full items-center justify-between gap-2 px-3 py-2 text-left text-xs font-medium text-muted hover:text-fg"
                    >
                      <span className="flex items-center gap-1.5">
                        {thinkingOpen ? (
                          <ChevronDown className="h-3.5 w-3.5" aria-hidden />
                        ) : (
                          <ChevronRight className="h-3.5 w-3.5" aria-hidden />
                        )}
                        Thinking
                        {live.active && live.stage === 'thinking' ? <Spinner className="h-3 w-3 text-accent" /> : null}
                      </span>
                      <span className="tabular-nums text-[11px] text-faint">
                        {live.thinking_chars.toLocaleString()} chars
                        {live.thinking_truncated ? ' (capped)' : ''}
                      </span>
                    </button>
                    {thinkingOpen ? (
                      <div
                        ref={thinkingScroll.ref}
                        onScroll={thinkingScroll.onScroll}
                        className="scroll-thin max-h-48 overflow-y-auto whitespace-pre-wrap break-words border-t border-border/60 px-3 py-2 font-mono text-[11px] italic leading-relaxed text-muted"
                      >
                        {live.thinking_text || 'Thinking…'}
                      </div>
                    ) : null}
                  </section>
                ) : null}

                {live.output_text || live.stage === 'writing' || live.status === 'completed' ? (
                  <section className="rounded-lg border border-border bg-bg/60">
                    <div className="flex items-center justify-between gap-2 border-b border-border/60 px-3 py-2">
                      <span className="flex items-center gap-1.5 text-xs font-medium text-fg">
                        {live.status === 'completed' ? 'Summary' : 'Writing summary'}
                        {live.active && live.stage === 'writing' ? <Spinner className="h-3 w-3 text-accent" /> : null}
                      </span>
                      <div className="flex items-center gap-2">
                        <span className="tabular-nums text-[11px] text-faint">
                          {live.words.toLocaleString()} words · {live.output_chars.toLocaleString()} chars
                          {live.output_truncated ? ' (capped)' : ''}
                        </span>
                        <Button variant="ghost" onClick={() => void handleCopy()} className="h-6 px-2 text-[11px]">
                          {copyState === 'copied' ? (
                            <Check className="h-3 w-3" aria-hidden />
                          ) : (
                            <Copy className="h-3 w-3" aria-hidden />
                          )}
                          {copyState === 'copied' ? 'Copied' : copyState === 'failed' ? 'Copy failed' : 'Copy'}
                        </Button>
                      </div>
                    </div>
                    <div
                      ref={outputScroll.ref}
                      onScroll={outputScroll.onScroll}
                      className="scroll-thin max-h-[45dvh] overflow-y-auto whitespace-pre-wrap break-words px-3 py-2.5 font-mono text-xs leading-relaxed text-fg"
                    >
                      {live.output_text}
                      {live.active && live.stage === 'writing' ? (
                        <span className="ml-0.5 inline-block h-3.5 w-1.5 animate-pulse bg-accent align-middle" aria-hidden />
                      ) : null}
                    </div>
                  </section>
                ) : (
                  <div className="flex flex-col items-start gap-2 rounded-lg border border-border/70 bg-bg/40 px-3.5 py-3 text-xs text-muted">
                    <p>
                      {live.input
                        ? `Reading ${live.input.older_message_count} older messages (${approxKChars(live.input.input_chars)})${live.model ? ` with ${live.model}` : ''}…`
                        : `Waiting for the compactor${live.model ? ` (${live.model})` : ''}…`}
                    </p>
                    {live.input ? (
                      <Button variant="secondary" onClick={() => setTab('reading')} className="h-7 px-2.5 text-xs">
                        View Reading tab
                      </Button>
                    ) : null}
                  </div>
                )}
              </div>
            ) : (
              <CompactionReadingTab
                input={live.input ?? null}
                model={live.model}
                prevOpen={prevOpen}
                setPrevOpen={setPrevOpen}
              />
            )}
          </>
        )}
      </div>
    </Sheet>
  );
}

function MetadataStrip({ live, elapsedMs }: { live: CompactionLiveSnapshot; elapsedMs: number }) {
  const input = live.input;
  const tokensBefore = input?.context_tokens_before ?? input?.tokens_before;
  return (
    <div className="flex flex-wrap items-center gap-x-2.5 gap-y-1.5 rounded-lg border border-border/60 bg-fg/[0.03] px-3 py-2 text-[11px] text-muted">
      <span
        className={clsx(
          'rounded-full px-2 py-0.5 font-medium',
          live.status === 'running'
            ? 'bg-accent/15 text-accent'
            : live.status === 'completed'
              ? 'bg-success/15 text-success'
              : live.status === 'failed'
                ? 'bg-danger/15 text-danger'
                : 'bg-fg/10 text-muted',
        )}
      >
        {live.status === 'running' ? STAGE_BADGE[live.stage] : STATUS_BADGE[live.status]}
      </span>
      {live.attempt > 1 ? (
        <span className="rounded-full bg-warn/15 px-2 py-0.5 font-medium text-warn">Attempt {live.attempt}</span>
      ) : null}
      {live.model ? <span className="font-mono text-fg/90">{live.model}</span> : null}
      <span className="tabular-nums text-faint">{formatDuration(Math.max(0, elapsedMs))}</span>
      {input ? (
        <span className="tabular-nums">
          {input.older_message_count} read · {input.kept_turns} turns kept
        </span>
      ) : null}
      <span className="tabular-nums">{live.words.toLocaleString()} words</span>
      {live.status === 'completed' && tokensBefore !== undefined && live.tokens_after != null ? (
        <span className="tabular-nums text-fg/90">
          {tokensBefore.toLocaleString()} → {live.tokens_after.toLocaleString()} tokens
        </span>
      ) : null}
    </div>
  );
}
