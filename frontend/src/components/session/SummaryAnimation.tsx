import { clsx } from 'clsx';
import type { CSSProperties } from 'react';
import type { SummaryStage } from '../../session/summaryProgress';

/** Message lines above the block they condense into. */
const LINES = [
  { y: 5, width: 32 },
  { y: 12, width: 24 },
  { y: 19, width: 29 },
  { y: 26, width: 20 },
];
const BLOCK_Y = 35;

/**
 * Message lines folding into one block. The motion per stage is in `index.css`
 * (`.condense-*`); it is decoration, the stage is always also written out.
 */
export function SummaryAnimation({ stage, className }: { stage: SummaryStage; className?: string }) {
  return (
    <svg
      viewBox="0 0 48 48"
      aria-hidden
      data-stage={stage}
      className={clsx('condense', `condense-${stage}`, stage === 'waiting' ? 'text-muted' : 'text-progress', className)}
      fill="currentColor"
    >
      {LINES.map((line, index) => (
        <rect
          key={line.y}
          className="condense-line"
          x={8}
          y={line.y}
          width={line.width}
          height={4}
          rx={2}
          style={{ '--drop': `${BLOCK_Y + 2 - line.y}px`, '--i': index } as CSSProperties}
        />
      ))}
      <rect className="condense-block" x={8} y={BLOCK_Y} width={32} height={9} rx={3} />
    </svg>
  );
}
