import { useMemo } from 'react';
import type { ToolCard as ToolCardState } from '../../session/state';
import { AttachedSessionRow } from './tools/AttachedSessionRow';
import { DiffToolCard } from './tools/DiffToolCard';
import { QuietToolRow } from './tools/QuietToolRow';
import { selectRenderer, toolKind } from './tools/registry';
import { SubagentRow } from './tools/SubagentRow';

/**
 * Dispatches a tool call: file edits keep their (open) diff cards, delegated
 * agents get a compact subagent row, created sessions a session row, and
 * everything else a quiet one-line row.
 */
export function ToolCard({ card }: { card: ToolCardState }) {
  const renderer = useMemo(() => selectRenderer(card.name, card.args), [card.name, card.args]);
  const kind = toolKind(renderer, card.name, card.steered);
  if (kind === 'diff' && renderer.kind === 'diff') return <DiffToolCard card={card} diff={renderer.diff} />;
  if (kind === 'subagent') return <SubagentRow card={card} />;
  if (kind === 'session') return <AttachedSessionRow card={card} />;
  return <QuietToolRow card={card} command={renderer.kind === 'shell' ? renderer.command : null} />;
}
