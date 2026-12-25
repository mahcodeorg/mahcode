// The line under a message the agent has not picked up yet: what it waits for,
// and the actions that apply to it.

import { Clock, Pencil, X, Zap } from 'lucide-react';
import { createContext, useContext, useState, type ReactNode } from 'react';
import type { WaitingMessage } from '../../api/types';
import { formatDuration } from '../../lib/format';
import type { UserItem } from '../../session/state';
import { useNow } from './tools/SubagentRow';

export interface WaitingMessages {
  waiting: WaitingMessage[];
  /** Absent in view-only transcripts. Returns false when it could not be sent. */
  onForce?: (messageId: string) => boolean;
  compacting?: boolean;
  summarizing?: boolean;
  compactingSince?: number | null;
  /** Messages held for a compaction can be taken back. */
  onRemove?: (messageId: string) => void;
  onEdit?: (messageId: string, text: string) => void;
}

export const WaitingContext = createContext<WaitingMessages>({ waiting: [] });

const actionClass =
  'inline-flex min-h-[28px] items-center gap-1 rounded-md border border-border bg-surface px-2 font-medium text-muted transition-colors hover:border-fg/30 hover:text-fg disabled:cursor-default disabled:opacity-60 touch:min-h-[44px] touch:px-3';

function Action({ icon, children, ...props }: { icon: ReactNode; children: ReactNode; disabled?: boolean; title?: string; onClick: () => void }) {
  return (
    <button type="button" className={actionClass} {...props}>
      {icon}
      {children}
    </button>
  );
}

/** Outside the live region, so the clock is never read out. */
function Elapsed({ since }: { since: number }) {
  const now = useNow(true);
  return <span className="tabular-nums">{formatDuration(Math.max(0, now - since))}</span>;
}

export function WaitingNote({ item }: { item: UserItem }) {
  const { waiting, onForce, compacting = false, summarizing = false, compactingSince = null, onRemove, onEdit } = useContext(WaitingContext);
  const [asked, setAsked] = useState(false);
  const entry = waiting.find((m) => m.id === item.key);
  const delivery = entry ? 'steering' : item.delivery;
  const held = Boolean(entry?.after_compaction || item.held);
  if (!delivery && !held) return null;
  const forcing = asked || Boolean(entry?.forcing);
  const label = compacting
    ? 'Sending after compaction'
    : held
      ? summarizing
        ? 'Queued, sends after the summary'
        : 'Queued behind the current reply'
      : delivery === 'sending'
        ? 'Sending'
        : delivery === 'queued'
          ? 'Queued'
          : 'Waiting for the current step to finish';
  return (
    <div className="mt-1 flex flex-wrap items-center justify-end gap-x-2 gap-y-1 text-xs text-faint">
      <span className="flex items-center gap-1">
        {compacting ? (
          <span className="spinner-ring h-3 w-3 shrink-0 text-progress" aria-hidden />
        ) : (
          <Clock className="h-3 w-3 shrink-0" aria-hidden />
        )}
        <span role="status">{label}</span>
        {compacting && compactingSince !== null ? <Elapsed since={compactingSince} /> : null}
      </span>
      {entry?.after_compaction && onEdit && (
        <Action icon={<Pencil className="h-3 w-3 shrink-0" aria-hidden />} onClick={() => onEdit(item.key, item.text)}>
          Edit
        </Action>
      )}
      {entry?.after_compaction && onRemove && (
        <Action icon={<X className="h-3 w-3 shrink-0" aria-hidden />} onClick={() => onRemove(item.key)}>
          Remove
        </Action>
      )}
      {entry?.can_force && !compacting && onForce && (
        <Action
          icon={<Zap className="h-3 w-3 shrink-0" aria-hidden />}
          disabled={forcing}
          title="Stops what is running and delivers your waiting messages"
          onClick={() => {
            if (onForce(item.key)) setAsked(true);
          }}
        >
          {forcing ? 'Interrupting…' : 'Interrupt and send now'}
        </Action>
      )}
    </div>
  );
}
