import { clsx } from 'clsx';
import { Check, CircleDashed, X } from 'lucide-react';
import { useState } from 'react';
import type { ToolCard as ToolCardState } from '../../../session/state';
import { Spinner } from '../../ui/primitives';

export const OUTPUT_PREVIEW_CHARS = 4000;

export function StatusIcon({ card }: { card: ToolCardState }) {
  if (!card.completed) return <Spinner className="text-accent" />;
  if (card.isError) return <X className="h-4 w-4 shrink-0 text-danger" aria-label="failed" />;
  if (card.child?.status === 'unknown') return <CircleDashed className="h-4 w-4 shrink-0 text-faint" />;
  return <Check className="h-4 w-4 shrink-0 text-success" aria-label="done" />;
}

export function Section({ label, tone, children }: { label: string; tone?: 'error'; children: string }) {
  return (
    <div>
      <div className="mb-1 text-[11px] font-semibold uppercase tracking-wide text-faint">{label}</div>
      <pre
        className={clsx(
          'scroll-thin max-h-80 overflow-auto whitespace-pre-wrap break-words rounded-md p-2.5 font-mono text-xs leading-relaxed',
          tone === 'error' ? 'bg-danger/10 text-danger' : 'bg-raised text-fg',
        )}
      >
        {children}
      </pre>
    </div>
  );
}

/** Tool output with a "show full output" escape hatch for long results. */
export function OutputSection({ output, isError, label }: { output: string; isError: boolean; label?: string }) {
  const [full, setFull] = useState(false);
  const truncated = !full && output.length > OUTPUT_PREVIEW_CHARS;
  return (
    <>
      <Section label={label ?? (isError ? 'Error' : 'Output')} tone={isError ? 'error' : undefined}>
        {truncated ? `${output.slice(0, OUTPUT_PREVIEW_CHARS)}\n…` : output || '(empty)'}
      </Section>
      {truncated && (
        <button type="button" className="min-h-[36px] text-xs font-medium text-accent" onClick={() => setFull(true)}>
          Show full output ({output.length.toLocaleString()} chars)
        </button>
      )}
    </>
  );
}

export function ChildBadge({ status }: { status: string }) {
  const styles: Record<string, string> = {
    running: 'bg-accent/10 text-accent',
    completed: 'bg-success/10 text-success',
    failed: 'bg-danger/10 text-danger',
    unknown: 'bg-raised text-muted',
  };
  return (
    <span className={clsx('hidden shrink-0 rounded-full px-2 py-0.5 text-[11px] font-medium sm:inline', styles[status] ?? styles.unknown)}>
      {status}
    </span>
  );
}
