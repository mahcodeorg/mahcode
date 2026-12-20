import { clsx } from 'clsx';
import { Bot, Check, CircleDashed, X } from 'lucide-react';
import { useContext, useEffect, useState } from 'react';
import { formatDuration, prettyJson } from '../../../lib/format';
import type { ChildStatus, ToolCard as ToolCardState } from '../../../session/state';
import { Spinner } from '../../ui/primitives';
import { TimelineRow } from '../timeline/TimelineRow';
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
 * Compact delegated-agent row (§6.4): `"Started worker <agent> ↗"` built on
 * `TimelineRow`. Opens the child transcript in the overlay; expands the latest
 * worker summary inline when available on the client.
 */
export function SubagentRow({ card, defaultOpen = false }: { card: ToolCardState; defaultOpen?: boolean }) {
  const openChild = useContext(OpenChildContext);
  const state = subagentState(card);
  const now = useNow(state === 'running');
  const elapsed = subagentElapsed(card, now);
  const { agent, task } = subagentLabel(card);
  const ref = childRefFor(card);
  const childId = ref?.sessionId;
  const canOpen = Boolean(openChild && ref);
  const running = state === 'running';
  const summary = card.child?.summary;

  return (
    <div className="my-1" data-subagent-state={state} data-child-id={childId}>
      <TimelineRow
        icon={<SubagentGlyph state={state} />}
        badge={<Bot className={clsx('h-3.5 w-3.5', running ? 'text-accent' : 'text-muted')} aria-hidden />}
        prefix="Started worker"
        title={agent}
        subtitle={task || undefined}
        meta={`${STATUS_TEXT[state]}${elapsed !== null ? ` · ${formatDuration(elapsed)}` : ''}`}
        tone={running ? 'running' : state === 'failed' ? 'failed' : 'default'}
        onOpen={canOpen && openChild && ref ? () => openChild(ref) : undefined}
        openLabel={`Open ${agent}`}
        openHasPopup={canOpen}
        defaultOpen={defaultOpen}
        aria-label={`${agent} subagent, ${STATUS_TEXT[state]}${canOpen ? ', open transcript' : ''}`}
      >
        {canOpen ? (
          summary ? (
            <p className="whitespace-pre-wrap break-words py-1 text-fg/90">{summary}</p>
          ) : undefined
        ) : (
          <>
            <Section label="Arguments">{prettyJson(card.args)}</Section>
            {card.output !== null && <OutputSection output={card.output} isError={card.isError} />}
          </>
        )}
      </TimelineRow>
    </div>
  );
}
