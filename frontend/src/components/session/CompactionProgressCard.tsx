import type { SummaryProgress } from '../../session/summaryProgress';
import { SummaryProgressCard } from './SummaryProgressCard';

export interface CompactionProgressCardProps {
  /** Stage of the checkpoint being written. */
  progress: SummaryProgress | null;
  /** When the compaction started (ms since epoch). */
  startedAt: number | null;
}

/** The progress card shown while a session or bot is compacting. */
export function CompactionProgressCard({ progress, startedAt }: CompactionProgressCardProps) {
  return (
    <SummaryProgressCard
      testId="compaction-progress-card"
      headline="Compacting session…"
      hint="Recent messages are kept verbatim."
      startedAt={startedAt ?? undefined}
      progress={progress}
      footnote="The chat is locked until compaction finishes."
    />
  );
}
