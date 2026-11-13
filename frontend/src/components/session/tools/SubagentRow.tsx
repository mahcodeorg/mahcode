import { clsx } from 'clsx';
import { Bot, Check, ChevronRight, CircleDashed, PanelRightOpen, X } from 'lucide-react';
import { useContext, useEffect, useState } from 'react';
import { formatDuration, prettyJson } from '../../../lib/format';
import type { ChildStatus, ToolCard as ToolCardState } from '../../../session/state';
import { Spinner } from '../../ui/primitives';
import { OutputSection, Section } from './parts';
import { childRefFor, OpenChildContext, subagentElapsed, subagentLabel, subagentState } from './subagent';

/** Re-renders every `intervalMs` while `active` (live elapsed counters). */
export function useNow(active: boolean, intervalMs = 1000): number {
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    if (!active) return;
    setNow(Date.now());
    const timer = setInterval(() => setNow(Date.now()), intervalMs);
    return () => clearInterval(timer);
  }, [active, intervalMs]);
  return now;
}

export const STATUS_TEXT: Record<ChildStatus, string> = {
  running: 'Working',
  completed: 'Done',
  failed: 'Failed',
  unknown: 'Status unknown',
};

export function SubagentGlyph({ state }: { state: ChildStatus }) {
  if (state === 'running') return <Spinner className="h-3.5 w-3.5 text-accent" />;
  if (state === 'failed') return <X className="h-3.5 w-3.5 shrink-0 text-danger" aria-label="failed" />;
  if (state === 'unknown') return <CircleDashed className="h-3.5 w-3.5 shrink-0 text-faint" aria-label="status unknown" />;
  return <Check className="h-3.5 w-3.5 shrink-0 text-success/80" aria-label="done" />;
}

/**
 * Compact delegated-agent row: agent name, short task, status and elapsed
 * time, with a shimmer sweep while it works. Opens the child transcript in
 * the read-only overlay when the child session is known.
 */
export function SubagentRow({ card, defaultOpen = false }: { card: ToolCardState; defaultOpen?: boolean }) {
  const openChild = useContext(OpenChildContext);
  const state = subagentState(card);
  const now = useNow(state === 'running');
  const elapsed = subagentElapsed(card, now);
  const { agent, task } = subagentLabel(card);
  const [open, setOpen] = useState(defaultOpen);
  const ref = childRefFor(card);
  const childId = ref?.sessionId;
  const canOpen = Boolean(openChild && ref);
  const running = state === 'running';

  const onClick = () => {
    if (openChild && ref) openChild(ref);
    else setOpen((v) => !v);
  };

  return (
    <div className="-mx-2.5 my-1" data-subagent-state={state} data-child-id={childId}>
      <button
        type="button"
        onClick={onClick}
        aria-expanded={canOpen ? undefined : open}
        aria-haspopup={canOpen ? 'dialog' : undefined}
        aria-label={`${agent} subagent, ${STATUS_TEXT[state]}${canOpen ? ', open transcript' : ''}`}
        className={clsx(
          'group relative flex min-h-[32px] w-full max-w-full items-center gap-2 overflow-hidden rounded-md border px-2.5 py-1 text-left text-[13px] transition-colors',
          running ? 'subagent-working border-accent/25 bg-accent/[0.04]' : 'border-transparent hover:bg-raised/60',
          state === 'failed' && 'border-danger/25',
        )}
      >
        <span className="flex w-4 shrink-0 justify-center">
          <SubagentGlyph state={state} />
        </span>
        <Bot className={clsx('h-3.5 w-3.5 shrink-0', running ? 'text-accent' : 'text-muted')} aria-hidden />
        <span className={clsx('shrink-0 font-medium', running ? 'shimmer-text' : state === 'failed' ? 'text-danger' : 'text-fg/90')}>
          {agent}
        </span>
        {task && <span className="min-w-0 flex-1 truncate text-xs text-muted">{task}</span>}
        {!task && <span className="flex-1" />}
        <span className="shrink-0 text-[11px] tabular-nums text-faint">
          {STATUS_TEXT[state]}
          {elapsed !== null && ` · ${formatDuration(elapsed)}`}
        </span>
        {canOpen ? (
          <PanelRightOpen className="h-3.5 w-3.5 shrink-0 text-faint group-hover:text-muted" aria-hidden />
        ) : (
          <ChevronRight className={clsx('h-3.5 w-3.5 shrink-0 text-faint transition-transform', open && 'rotate-90')} aria-hidden />
        )}
      </button>
      {!canOpen && open && (
        <div className="mb-2 ml-[17px] mr-2.5 mt-1 space-y-2.5 border-l-2 border-border pl-4">
          <Section label="Arguments">{prettyJson(card.args)}</Section>
          {card.output !== null && <OutputSection output={card.output} isError={card.isError} />}
        </div>
      )}
    </div>
  );
}
