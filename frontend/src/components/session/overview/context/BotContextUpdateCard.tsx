// The Bot Overview's animated card for a running Bot Context update. Nothing
// about an update appears in the chat or above the composer.

import { clsx } from 'clsx';
import { CircleCheck, TriangleAlert, X } from 'lucide-react';
import { useEffect, useRef, useState } from 'react';
import type { BotContextProgress, BotContextStage } from '../../../../api/botContext';
import { retryText, WAITING_FOR_SLOT } from '../../../../lib/format';
import type { BotContextHandle } from '../../../../session/useBotContext';
import { STAGE_LABELS } from './contextText';

/** How long "Bot Context updated" stays. */
export const DONE_MS = 3000;
/** The open and close transition. */
const SLIDE_MS = 300;

/** How far into its part each stage is. */
const STAGE_SHARE: Record<BotContextStage, number> = {
  reading: 0.05,
  extracting: 0.3,
  verifying: 0.65,
  saving: 0.85,
  cleaning: 0.92,
};

export function progressFraction(progress: BotContextProgress | null): number {
  if (!progress || progress.chunks < 1) return 0;
  const done = Math.max(0, progress.chunk - 1) + STAGE_SHARE[progress.stage];
  return Math.min(1, done / progress.chunks);
}

type Phase = 'hidden' | 'running' | 'done' | 'failed';

export function BotContextUpdateCard({ context, onOpen }: { context: BotContextHandle; onOpen?: () => void }) {
  const { data, progress } = context;
  const updating = data?.updating ?? false;
  const [phase, setPhase] = useState<Phase>(updating ? 'running' : 'hidden');
  const [announcement, setAnnouncement] = useState('');
  const wasUpdating = useRef(updating);
  // The bar never goes back within one run.
  const furthest = useRef(0);

  const lastError = data?.last_error ?? null;
  useEffect(() => {
    if (updating === wasUpdating.current) return;
    wasUpdating.current = updating;
    if (updating) {
      furthest.current = 0;
      setPhase('running');
      setAnnouncement('Updating Bot Context');
    } else {
      setPhase(lastError ? 'failed' : 'done');
      setAnnouncement(lastError ? 'Bot Context update failed' : 'Bot Context updated');
    }
  }, [updating, lastError]);

  useEffect(() => {
    if (phase !== 'done') return;
    const timer = setTimeout(() => setPhase('hidden'), DONE_MS);
    return () => clearTimeout(timer);
  }, [phase]);

  // Mounted closed and opened a frame later, and kept until it has closed.
  const visible = phase !== 'hidden';
  const [mounted, setMounted] = useState(visible);
  const [open, setOpen] = useState(visible);
  const shown = useRef<Exclude<Phase, 'hidden'>>('running');
  if (phase !== 'hidden') shown.current = phase;
  useEffect(() => {
    if (visible) {
      setMounted(true);
      const frame = requestAnimationFrame(() => setOpen(true));
      return () => cancelAnimationFrame(frame);
    }
    setOpen(false);
    const timer = setTimeout(() => setMounted(false), SLIDE_MS);
    return () => clearTimeout(timer);
  }, [visible]);

  furthest.current = Math.max(furthest.current, progressFraction(progress));

  return (
    <>
      <span role="status" className="sr-only">
        {announcement}
      </span>
      {mounted ? (
        <div
          className={clsx(
            'grid transition-[grid-template-rows,opacity] duration-300 ease-out motion-reduce:transition-none',
            open ? 'grid-rows-[1fr] opacity-100' : 'grid-rows-[0fr] opacity-0',
          )}
        >
          <div className="min-h-0 overflow-hidden">
            <Card
              phase={shown.current}
              progress={progress}
              fraction={furthest.current}
              error={lastError}
              onOpen={onOpen}
              onDismiss={() => setPhase('hidden')}
            />
          </div>
        </div>
      ) : null}
    </>
  );
}

function Card({
  phase,
  progress,
  fraction,
  error,
  onOpen,
  onDismiss,
}: {
  phase: Exclude<Phase, 'hidden'>;
  progress: BotContextProgress | null;
  fraction: number;
  error: string | null;
  onOpen?: () => void;
  onDismiss: () => void;
}) {
  const running = phase === 'running';
  const note = progress?.queued ? WAITING_FOR_SLOT : progress?.retry ? retryText(progress.retry) : null;
  const waiting = running && note !== null;
  const lively = running && !waiting;
  const stage = progress ? STAGE_LABELS[progress.stage] : 'Starting…';
  const part = progress && progress.chunks > 1 ? `part ${progress.chunk} of ${progress.chunks}` : null;

  return (
    <div className="p-1.5">
      <div
        data-testid="bot-context-update-card"
        data-state={waiting ? 'waiting' : phase}
        className={clsx(
          'relative rounded-xl border',
          lively && 'snake-border snake-border-glow context-card-glow',
          !lively && 'p-[1.5px]',
          phase === 'failed' ? 'border-danger/40' : !lively && 'border-border',
        )}
      >
        <div className="relative rounded-[10.5px] bg-panel">
          <button
            type="button"
            onClick={onOpen}
            aria-label="Show Bot Context page"
            className={clsx(
              'block w-full rounded-[10.5px] px-3 py-2.5 text-left focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[rgb(var(--accent))]',
              phase === 'failed' && 'pr-9',
            )}
          >
            <span className="flex items-center gap-2 text-[12px] font-medium text-fg">
              {phase === 'done' ? (
                <CircleCheck className="h-3.5 w-3.5 shrink-0 text-success" aria-hidden />
              ) : phase === 'failed' ? (
                <TriangleAlert className="h-3.5 w-3.5 shrink-0 text-danger" aria-hidden />
              ) : (
                <span
                  className={clsx('spinner-ring h-3 w-3 shrink-0', waiting ? 'text-muted' : 'text-progress')}
                  aria-hidden
                />
              )}
              <span className={clsx(lively && 'shimmer-progress', waiting && 'text-muted')}>
                {phase === 'done'
                  ? 'Bot Context updated'
                  : phase === 'failed'
                    ? 'Bot Context update failed'
                    : 'Updating Bot Context…'}
              </span>
            </span>
            {running ? (
              <>
                <span className="mt-1.5 flex items-baseline justify-between gap-2 text-[11px] text-muted">
                  <span key={stage} className="stage-in min-w-0 truncate">
                    {stage}
                  </span>
                  {part ? <span className="shrink-0 tabular-nums text-faint">{part}</span> : null}
                </span>
                {note ? <span className="mt-0.5 block text-[11px] text-warn">{note}</span> : null}
                <span className="mt-1.5 block h-1 overflow-hidden rounded-full bg-fg/10">
                  <span
                    data-testid="bot-context-update-bar"
                    className={clsx(
                      'block h-full w-full origin-left rounded-full transition-transform duration-700 ease-out motion-reduce:transition-none',
                      waiting ? 'bg-muted' : 'bg-[rgb(var(--progress))]',
                    )}
                    style={{ transform: `scaleX(${fraction})` }}
                  />
                </span>
              </>
            ) : null}
            {phase === 'failed' && error ? (
              <span className="mt-1 line-clamp-2 break-words text-[11px] text-danger">{error}</span>
            ) : null}
          </button>
          {phase === 'failed' ? (
            <button
              type="button"
              onClick={onDismiss}
              aria-label="Dismiss"
              className="absolute right-1.5 top-1.5 inline-flex h-6 w-6 items-center justify-center rounded-md text-faint hover:bg-fg/[0.07] hover:text-fg touch:h-9 touch:w-9"
            >
              <X className="h-3.5 w-3.5" aria-hidden />
            </button>
          ) : null}
        </div>
      </div>
    </div>
  );
}
