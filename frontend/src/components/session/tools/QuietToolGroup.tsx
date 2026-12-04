import { clsx } from 'clsx';
import { Check, ChevronRight, Minus, X } from 'lucide-react';
import { useState } from 'react';
import type { ToolCard as ToolCardState } from '../../../session/state';
import { Spinner } from '../../ui/primitives';
import { QuietToolRow } from './QuietToolRow';
import { selectRenderer, toolKind } from './registry';

export type ToolSegment =
  | { kind: 'single'; card: ToolCardState }
  | { kind: 'quiet-group'; cards: ToolCardState[] };

/**
 * Groups consecutive quiet tool calls (2+) while keeping non-quiet tools
 * (diff cards, subagent rows) and isolated quiet calls standalone in order.
 */
export function groupToolCards(cards: ToolCardState[]): ToolSegment[] {
  const segments: ToolSegment[] = [];
  let quietRun: ToolCardState[] = [];

  const flushQuiet = () => {
    if (quietRun.length === 0) return;
    if (quietRun.length === 1) {
      segments.push({ kind: 'single', card: quietRun[0]! });
    } else {
      segments.push({ kind: 'quiet-group', cards: quietRun });
    }
    quietRun = [];
  };

  for (const card of cards) {
    const renderer = selectRenderer(card.name, card.args);
    if (toolKind(renderer, card.name) === 'quiet') {
      quietRun.push(card);
    } else {
      flushQuiet();
      segments.push({ kind: 'single', card });
    }
  }
  flushQuiet();
  return segments;
}

/**
 * Collapsible accordion card for 2+ consecutive quiet tool calls.
 * Surfaces running state and failed counts clearly without cluttering the feed.
 */
export function QuietToolGroup({
  cards,
  defaultOpen = true,
}: {
  cards: ToolCardState[];
  defaultOpen?: boolean;
}) {
  const [open, setOpen] = useState(defaultOpen);
  const total = cards.length;
  const running = cards.some((c) => !c.completed);
  const failed = cards.filter((c) => c.completed && c.isError).length;
  const interrupted = cards.filter((c) => c.interrupted && !c.isError).length;

  const label = running
    ? `Executing ${total} steps…`
    : failed > 0
      ? `Executed ${total} steps (${failed} failed)`
      : interrupted > 0
        ? `Executed ${total} steps (${interrupted} interrupted)`
        : `Executed ${total} steps`;

  return (
    <div
      className={clsx(
        'quiet-tool-group my-1.5 overflow-hidden rounded-xl border bg-surface dark:bg-[#18181b]',
        failed > 0 ? 'border-danger/40' : 'border-border/80',
      )}
    >
      <button
        type="button"
        onClick={() => setOpen((v) => !v)}
        aria-expanded={open}
        className="flex min-h-[36px] w-full items-center gap-2 px-3 py-1.5 text-left text-xs transition-colors hover:bg-raised/60"
      >
        <span className="flex w-4 shrink-0 justify-center">
          {running ? (
            <Spinner className="h-3.5 w-3.5 text-accent" />
          ) : failed > 0 ? (
            <X className="h-3.5 w-3.5 text-danger" aria-label="failed" />
          ) : interrupted > 0 ? (
            <Minus className="h-3.5 w-3.5 text-faint" aria-label="interrupted" />
          ) : (
            <Check className="h-3.5 w-3.5 text-success" aria-label="done" />
          )}
        </span>
        <span className={clsx('min-w-0 flex-1 truncate font-medium', failed > 0 ? 'text-danger' : 'text-muted')}>
          {label}
        </span>
        {running ? (
          <span className="shrink-0 rounded-full bg-accent/10 px-2 py-0.5 text-[11px] font-medium text-accent">
            Running
          </span>
        ) : failed > 0 ? (
          <span className="shrink-0 rounded-full border border-danger/30 bg-danger/10 px-2 py-0.5 text-[11px] font-medium text-danger">
            {failed} failed
          </span>
        ) : interrupted > 0 ? (
          <span className="shrink-0 rounded-full border border-border/60 bg-raised/60 px-2 py-0.5 text-[11px] font-medium text-faint">
            {interrupted} interrupted
          </span>
        ) : (
          <span className="shrink-0 rounded-full bg-success/10 px-2 py-0.5 text-[11px] font-medium text-success">
            Done
          </span>
        )}
        <ChevronRight
          className={clsx('h-3.5 w-3.5 shrink-0 text-faint transition-transform', open && 'rotate-90')}
          aria-hidden
        />
      </button>

      {open && (
        <div className="space-y-0.5 border-t border-border/60 px-3 py-1.5">
          {cards.map((card) => {
            const renderer = selectRenderer(card.name, card.args);
            return (
              <QuietToolRow
                key={card.callId}
                card={card}
                command={renderer.kind === 'shell' ? renderer.command : null}
              />
            );
          })}
        </div>
      )}
    </div>
  );
}
