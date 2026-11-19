import { clsx } from 'clsx';
import { Check, CircleDashed, X } from 'lucide-react';
import { useState } from 'react';
import type { ToolCard as ToolCardState } from '../../../session/state';
import { CopyButton } from '../../ui/CopyButton';
import { Spinner } from '../../ui/primitives';

export const OUTPUT_PREVIEW_CHARS = 4000;

export function StatusIcon({ card }: { card: ToolCardState }) {
  if (!card.completed) return <Spinner className="text-accent" />;
  if (card.isError) return <X className="h-4 w-4 shrink-0 text-danger" aria-label="failed" />;
  if (card.child?.status === 'unknown') return <CircleDashed className="h-4 w-4 shrink-0 text-faint" />;
  return <Check className="h-4 w-4 shrink-0 text-success" aria-label="done" />;
}

export function Section({
  label,
  tone,
  copyValue,
  children,
}: {
  label: string;
  tone?: 'error';
  copyValue?: string;
  children: string;
}) {
  return (
    <div className="group/section">
      <div className="mb-1 flex items-center justify-between gap-2">
        <span className="text-[11px] font-semibold uppercase tracking-wide text-faint">{label}</span>
        <CopyButton
          text={copyValue ?? children}
          label={`Copy ${label.toLowerCase()}`}
          className="can-hover:opacity-0 can-hover:group-hover/section:opacity-100 can-hover:group-focus-within/section:opacity-100 can-hover:focus-visible:opacity-100"
        />
      </div>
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
      <Section
        label={label ?? (isError ? 'Error' : 'Output')}
        tone={isError ? 'error' : undefined}
        copyValue={output || '(empty)'}
      >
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
