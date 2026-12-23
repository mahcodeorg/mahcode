import { SummaryProgressCard, type SummaryPreview } from './SummaryProgressCard';

/** The progress card shown while a session or bot is compacting. */
export function CompactionProgressCard({
  preview,
  startedAt,
}: {
  /** Live preview of the checkpoint being written. */
  preview: SummaryPreview | null;
  /** When the compaction started (ms since epoch). */
  startedAt: number | null;
}) {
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
