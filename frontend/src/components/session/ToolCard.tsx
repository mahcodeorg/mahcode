import { clsx } from 'clsx';
import { Bot, ChevronRight, SquareTerminal, Wrench } from 'lucide-react';
import { useMemo, useState } from 'react';
import { prettyJson } from '../../lib/format';
import { SUBAGENT_TOOLS, type ToolCard as ToolCardState } from '../../session/state';
import { DiffToolCard } from './tools/DiffToolCard';
import { ChildBadge, OutputSection, Section, StatusIcon } from './tools/parts';
import { selectRenderer, toolSummary } from './tools/registry';

/** Dispatches a tool call to its per-tool renderer (diffs for file edits), else the generic card. */
export function ToolCard({ card }: { card: ToolCardState }) {
  const renderer = useMemo(() => selectRenderer(card.name, card.args), [card.name, card.args]);
  if (renderer.kind === 'diff') return <DiffToolCard card={card} diff={renderer.diff} />;
  return <GenericToolCard card={card} command={renderer.kind === 'shell' ? renderer.command : null} />;
}

function GenericToolCard({ card, command }: { card: ToolCardState; command: string | null }) {
  const [open, setOpen] = useState(false);
  const isSubagent = SUBAGENT_TOOLS.has(card.name);
  const summary = toolSummary(card.name, card.args);
  const Icon = isSubagent ? Bot : command !== null ? SquareTerminal : Wrench;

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
        <Icon className={clsx('shrink-0', isSubagent ? 'h-4 w-4 text-muted' : 'h-3.5 w-3.5 text-faint')} />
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
          {command !== null ? (
            <Section label="Command">{`$ ${command}`}</Section>
          ) : (
            <Section label="Arguments">{prettyJson(card.args)}</Section>
          )}
          {card.output !== null && <OutputSection output={card.output} isError={card.isError} />}
        </div>
      )}
    </div>
  );
}
