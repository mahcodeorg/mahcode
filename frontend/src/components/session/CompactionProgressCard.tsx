import { clsx } from 'clsx';
import { CircleCheck, SkipForward, TriangleAlert } from 'lucide-react';
import { formatDuration } from '../../lib/format';
import { stepsLinger, type CompactionSteps, type StepStatus } from '../../session/compactionSteps';
import { Button, Spinner } from '../ui/primitives';
import { progressText } from './overview/context/contextText';
import { SummaryPreviewBox, SummaryProgressCard, type SummaryPreview } from './SummaryProgressCard';
import { useNow } from './tools/SubagentRow';

export interface CompactionProgressCardProps {
  /** Live preview of the checkpoint being written. */
  preview: SummaryPreview | null;
  /** When the compaction started (ms since epoch). */
  startedAt: number | null;
  /** False once the compaction is over and a failed context step is shown. */
  compacting?: boolean;
  steps?: CompactionSteps | null;
  /** The bot keeps a Bot Context, so the card shows two steps. */
  contextEnabled?: boolean;
  /** Its first reading of the history is unfinished: nothing waits for it. */
  contextBuilding?: boolean;
  onDismiss?: () => void;
}

/** Whether the card has anything to show. */
export function compactionCardVisible(compacting: boolean, steps: CompactionSteps | null): boolean {
  return compacting || stepsLinger(steps);
}

/** The progress card shown while a session or bot is compacting. */
export function CompactionProgressCard({
  preview,
  startedAt,
  compacting = true,
  steps = null,
  contextEnabled = false,
  contextBuilding = false,
  onDismiss,
}: CompactionProgressCardProps) {
  if (compacting && !contextEnabled && !steps?.context) {
    return (
      <SummaryProgressCard
        testId="compaction-progress-card"
        headline="Compacting session…"
        subline="Summarizing older turns while keeping recent messages verbatim."
        startedAt={startedAt ?? undefined}
        preview={preview}
        footnote="The chat is locked until compaction finishes."
      />
    );
  }
  return (
    <TwoStepCard
      preview={preview}
      startedAt={startedAt}
      compacting={compacting}
      steps={steps}
      building={contextBuilding}
      onDismiss={onDismiss}
    />
  );
}

function StepIcon({ status }: { status: StepStatus }) {
  if (status === 'done') return <CircleCheck className="mt-0.5 h-4 w-4 shrink-0 text-success" aria-hidden />;
  if (status === 'failed') return <TriangleAlert className="mt-0.5 h-4 w-4 shrink-0 text-danger" aria-hidden />;
  if (status === 'skipped') return <SkipForward className="mt-0.5 h-4 w-4 shrink-0 text-muted" aria-hidden />;
  return <Spinner className="mt-0.5 h-4 w-4 shrink-0 text-progress" />;
}

const STATUS_WORD: Record<StepStatus, string> = {
  running: 'Running',
  done: 'Done',
  failed: 'Failed',
  skipped: 'Skipped',
};

function Step({
  id,
  title,
  status,
  detail,
  children,
}: {
  id: string;
  title: string;
  status: StepStatus;
  detail: string;
  children?: React.ReactNode;
}) {
  return (
    <li className="flex items-start gap-2.5" data-testid={id} data-status={status}>
      <StepIcon status={status} />
      <div className="min-w-0 flex-1">
        <div className="flex items-baseline justify-between gap-2">
          <p className="text-[13px] font-medium text-fg">{title}</p>
          <span
            className={clsx(
              'shrink-0 text-[11px]',
              status === 'done'
                ? 'text-success'
                : status === 'failed'
                  ? 'text-danger'
                  : status === 'skipped'
                    ? 'text-muted'
                    : 'text-progress',
            )}
          >
            {STATUS_WORD[status]}
          </span>
        </div>
        <p className={clsx('text-xs', status === 'failed' ? 'text-danger' : 'text-muted')}>{detail}</p>
        {children}
      </div>
    </li>
  );
}

function TwoStepCard({
  preview,
  startedAt,
  compacting,
  steps,
  building,
  onDismiss,
}: {
  preview: SummaryPreview | null;
  startedAt: number | null;
  compacting: boolean;
  steps: CompactionSteps | null;
  building: boolean;
  onDismiss?: () => void;
}) {
  const now = useNow(compacting);
  const summary: StepStatus = steps?.summary ?? 'running';
  const isSkipped = summary === 'skipped';
  const context = steps?.context ?? null;
  const contextStatus = context?.status ?? 'running';

  const headline = compacting
    ? 'Compacting session…'
    : isSkipped
      ? contextStatus === 'running'
        ? 'Updating Bot Context…'
        : contextStatus === 'failed'
          ? 'Bot Context update failed'
          : 'Bot Context updated'
      : 'Session compacted';
  const shimmer = compacting || (isSkipped && contextStatus === 'running');

  const summaryDetail =
    summary === 'done'
      ? 'Older turns are summarized.'
      : summary === 'skipped'
        ? 'No older turns to summarize yet (recent turns are kept verbatim).'
        : 'Summarizing older turns while keeping recent messages verbatim.';

  const contextDetail =
    building && contextStatus === 'running'
      ? 'Still reading this bot’s history in the background. The chat does not wait for it.'
      : contextStatus === 'done'
        ? 'The page is up to date.'
        : contextStatus === 'failed'
          ? compacting
            ? 'Update failed. The compaction continues with the previous page.'
            : isSkipped
              ? 'Update failed. Your existing Bot Context page is unchanged.'
              : 'Update failed. The compaction still completed with the previous page.'
          : progressText(context, context ? 'Starting…' : 'Waiting to start…');

  const footnote = compacting
    ? 'The chat is locked until compaction finishes.'
    : isSkipped && contextStatus === 'running'
      ? 'Updating in the background — you can keep chatting.'
      : 'You can keep chatting.';

  return (
    <div className="shrink-0 px-4 pt-2 sm:px-8">
      <div
        role="status"
        aria-live="polite"
        data-testid="compaction-progress-card"
        className={clsx(
          'mx-auto w-full max-w-3xl rounded-xl border border-border shadow-sm',
          compacting && 'snake-border snake-border-glow',
        )}
      >
        <div className="relative max-h-[55dvh] overflow-y-auto rounded-[10.5px] bg-panel px-5 py-4">
          <div className="mb-3 flex items-center justify-between gap-3">
            <p className="min-w-0 text-[15px] font-medium leading-snug text-fg">
              <span className={clsx(shimmer && 'shimmer-progress')}>
                {headline}
              </span>
              {compacting && startedAt !== null ? (
                <span className="ml-2 text-xs font-normal tabular-nums text-faint">
                  {formatDuration(Math.max(0, now - startedAt))}
                </span>
              ) : null}
            </p>
            {!compacting && contextStatus !== 'running' && onDismiss ? (
              <Button variant="secondary" onClick={onDismiss} className="min-h-[34px] shrink-0 px-3 text-xs text-muted hover:text-fg">
                Dismiss
              </Button>
            ) : null}
          </div>
          <ul className="space-y-3">
            <Step
              id="compaction-step-summary"
              title="Writing summary"
              status={summary}
              detail={summaryDetail}
            >
              {summary === 'running' ? (
                <SummaryPreviewBox preview={preview ?? { text: '', thinking: '' }} testId="compaction-progress-card-preview" />
              ) : null}
            </Step>
            <Step id="compaction-step-context" title="Updating Bot Context" status={contextStatus} detail={contextDetail} />
          </ul>
          <p className="mt-3 text-[11px] text-faint">
            {footnote}
          </p>
        </div>
      </div>
    </div>
  );
}
