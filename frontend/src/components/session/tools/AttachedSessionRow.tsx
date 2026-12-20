import { clsx } from 'clsx';
import { MessagesSquare } from 'lucide-react';
import { useContext } from 'react';
import { prettyJson } from '../../../lib/format';
import { shortModelLabel } from '../../../session/overviewModel';
import type { ToolCard as ToolCardState } from '../../../session/state';
import { TimelineRow } from '../timeline/TimelineRow';
import {
  AttachedSessionsContext,
  attachedSessionInfo,
  attachedSessionRef,
} from './attachedSession';
import { OutputSection, Section } from './parts';
import { STATUS_TEXT, SubagentGlyph } from './SubagentRow';

/**
 * Compact row for a session an agent created with `create_session` (§6.4):
 * `"Started worker <title> ↗"` built on `TimelineRow`. Opens the session in
 * the overlay when known; while the id is unknown it expands to the raw call.
 */
export function AttachedSessionRow({ card, defaultOpen = false }: { card: ToolCardState; defaultOpen?: boolean }) {
  const host = useContext(AttachedSessionsContext);
  const info = attachedSessionInfo(card, host?.sessions);
  const ref = attachedSessionRef(card, host?.sessions);
  const running = info.state === 'running';
  const canOpen = Boolean(host && ref);
  const model = shortModelLabel(info.model);

  return (
    <div className="my-1" data-attached-session-state={info.state} data-session-id={info.id ?? undefined}>
      <TimelineRow
        icon={<SubagentGlyph state={info.state} />}
        badge={<MessagesSquare className={clsx('h-3.5 w-3.5', running ? 'text-accent' : 'text-muted')} aria-hidden />}
        prefix="Started worker"
        title={info.title}
        subtitle={model || undefined}
        meta={STATUS_TEXT[info.state]}
        tone={running ? 'running' : info.state === 'failed' ? 'failed' : 'default'}
        onOpen={canOpen && host && ref ? () => host.open(ref) : undefined}
        openLabel={`Open ${info.title}`}
        openHasPopup={canOpen}
        defaultOpen={defaultOpen}
        aria-label={`${info.title} session, ${STATUS_TEXT[info.state]}${canOpen ? ', open session' : ''}`}
      >
        {!canOpen ? (
          <>
            <Section label="Arguments">{prettyJson(card.args)}</Section>
            {card.output !== null && <OutputSection output={card.output} isError={card.isError} />}
            {card.output === null && !card.completed && <p className="text-xs text-faint">Creating session…</p>}
          </>
        ) : undefined}
      </TimelineRow>
    </div>
  );
}
