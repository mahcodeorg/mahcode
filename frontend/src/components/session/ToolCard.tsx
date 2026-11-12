import { clsx } from 'clsx';
import { Bot, Check, ChevronRight, CircleDashed, Wrench, X } from 'lucide-react';
import { useState } from 'react';
import { prettyJson, summarizeToolArgs } from '../../lib/format';
import { SUBAGENT_TOOLS, type ToolCard as ToolCardState } from '../../session/state';
import { Spinner } from '../ui/primitives';

const OUTPUT_PREVIEW_CHARS = 4000;

function StatusIcon({ card }: { card: ToolCardState }) {
  if (!card.completed) return <Spinner className="text-accent" />;
  if (card.isError) return <X className="h-4 w-4 text-danger" />;
  if (card.child?.status === 'unknown') return <CircleDashed className="h-4 w-4 text-faint" />;
  return <Check className="h-4 w-4 text-success" />;
}

export function ToolCard({ card }: { card: ToolCardState }) {
  const [open, setOpen] = useState(false);
  const [full, setFull] = useState(false);
  const isSubagent = SUBAGENT_TOOLS.has(card.name);
  const summary = summarizeToolArgs(card.args);
  const output = card.output ?? '';
  const truncated = !full && output.length > OUTPUT_PREVIEW_CHARS;

  return (
    <div
      className={clsx(
        'my-1.5 overflow-hidden rounded-lg border bg-surface',
        card.isError ? 'border-danger/40' : 'border-border',
      )}
    >
      <button
        type="button"
        onClick={() => setOpen((v) => !v)}
        aria-expanded={open}
        className="flex min-h-[44px] w-full items-center gap-2 px-3 py-2 text-left hover:bg-raised/60"
      >
        <StatusIcon card={card} />
        {isSubagent ? <Bot className="h-4 w-4 shrink-0 text-muted" /> : <Wrench className="h-3.5 w-3.5 shrink-0 text-faint" />}
        <span className="shrink-0 font-mono text-[13px] font-medium">
          {isSubagent && card.child?.agent ? card.child.agent : card.name}
        </span>
        <span className="min-w-0 flex-1 truncate font-mono text-xs text-muted">{summary}</span>
        {card.child && <ChildBadge status={card.child.status} />}
        <ChevronRight className={clsx('h-4 w-4 shrink-0 text-faint transition-transform', open && 'rotate-90')} />
      </button>

      {open && (
        <div className="space-y-3 border-t border-border px-3 py-3">
          {card.child && (
            <div className="text-xs text-muted">
              <span className="font-medium text-fg">Subagent</span> {card.child.agent ?? ''}
              {card.child.model && <span className="font-mono"> · {card.child.model}</span>}
              <span className="font-mono"> · {card.child.sessionId.slice(0, 8)}</span>
              {card.child.summary && <p className="mt-2 whitespace-pre-wrap text-sm text-fg">{card.child.summary}</p>}
            </div>
          )}
          <Section label="Arguments">{prettyJson(card.args)}</Section>
          {card.output !== null && (
            <Section label={card.isError ? 'Error' : 'Output'} tone={card.isError ? 'error' : undefined}>
              {truncated ? `${output.slice(0, OUTPUT_PREVIEW_CHARS)}\n…` : output || '(empty)'}
            </Section>
          )}
          {truncated && (
            <button type="button" className="min-h-[36px] text-xs font-medium text-accent" onClick={() => setFull(true)}>
              Show full output ({output.length.toLocaleString()} chars)
            </button>
          )}
        </div>
      )}
    </div>
  );
}

function Section({ label, tone, children }: { label: string; tone?: 'error'; children: string }) {
  return (
    <div>
      <div className="mb-1 text-[11px] font-semibold uppercase tracking-wide text-faint">{label}</div>
      <pre
        className={clsx(
          'scroll-thin max-h-80 overflow-auto whitespace-pre-wrap break-words rounded-md bg-raised p-2.5 font-mono text-xs leading-relaxed',
          tone === 'error' ? 'text-danger' : 'text-fg',
        )}
      >
        {children}
      </pre>
    </div>
  );
}

function ChildBadge({ status }: { status: string }) {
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
