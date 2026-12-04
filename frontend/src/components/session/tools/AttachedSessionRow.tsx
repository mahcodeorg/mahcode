import { clsx } from 'clsx';
import { ChevronRight, MessagesSquare, PanelRightOpen } from 'lucide-react';
import { useContext, useState } from 'react';
import { prettyJson } from '../../../lib/format';
import { shortModelLabel } from '../../../session/overviewModel';
import type { ToolCard as ToolCardState } from '../../../session/state';
import {
  AttachedSessionsContext,
  attachedRowClick,
  attachedSessionInfo,
  attachedSessionRef,
} from './attachedSession';
import { OutputSection, Section } from './parts';
import { STATUS_TEXT, SubagentGlyph } from './SubagentRow';

/**
 * Compact row for a session an agent created with `create_session`: title,
 * model and live status, shimmering while it runs. Opens the session read-only
 * in the overlay; while the id is unknown it expands to the raw call.
 */
export function AttachedSessionRow({ card, defaultOpen = false }: { card: ToolCardState; defaultOpen?: boolean }) {
  const host = useContext(AttachedSessionsContext);
  const info = attachedSessionInfo(card, host?.sessions);
  const ref = attachedSessionRef(card, host?.sessions);
  const [open, setOpen] = useState(defaultOpen);
  const running = info.state === 'running';
  const canOpen = Boolean(host && ref);
  const model = shortModelLabel(info.model);

  return (
    <div className="-mx-2.5 my-1" data-attached-session-state={info.state} data-session-id={info.id ?? undefined}>
      <button
        type="button"
        onClick={() => attachedRowClick(host, ref, () => setOpen((v) => !v))}
        aria-expanded={canOpen ? undefined : open}
        aria-haspopup={canOpen ? 'dialog' : undefined}
        aria-label={`${info.title} session, ${STATUS_TEXT[info.state]}${canOpen ? ', open session' : ''}`}
        className={clsx(
          'group relative flex min-h-[32px] w-full max-w-full items-center gap-2 overflow-hidden rounded-md border px-2.5 py-1 text-left text-[13px] transition-colors',
          running ? 'subagent-working border-accent/25 bg-accent/[0.04]' : 'border-transparent hover:bg-raised/60',
          info.state === 'failed' && 'border-danger/25',
        )}
      >
        <span className="flex w-4 shrink-0 justify-center">
          <SubagentGlyph state={info.state} />
        </span>
        <MessagesSquare className={clsx('h-3.5 w-3.5 shrink-0', running ? 'text-accent' : 'text-muted')} aria-hidden />
        <span className={clsx('shrink-0 font-medium', running ? 'shimmer-text' : info.state === 'failed' ? 'text-danger' : 'text-fg/90')}>
          {info.title}
        </span>
        {model && <span className="min-w-0 flex-1 truncate text-xs text-muted">{model}</span>}
        {!model && <span className="flex-1" />}
        <span className="shrink-0 text-[11px] tabular-nums text-faint">{STATUS_TEXT[info.state]}</span>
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
          {card.output === null && !card.completed && <p className="text-xs text-faint">Creating session…</p>}
        </div>
      )}
    </div>
  );
}
