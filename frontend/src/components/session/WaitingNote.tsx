// The line under a message the running turn has not picked up yet, with the
// action that interrupts the work to deliver it (`force_steer`).

import { Clock, Zap } from 'lucide-react';
import { createContext, useContext, useState } from 'react';
import type { WaitingMessage } from '../../api/types';
import type { UserItem } from '../../session/state';

export interface WaitingMessages {
  waiting: WaitingMessage[];
  /** Absent in view-only transcripts. Returns false when it could not be sent. */
  onForce?: (messageId: string) => boolean;
}

export const WaitingContext = createContext<WaitingMessages>({ waiting: [] });

export function WaitingNote({ item }: { item: UserItem }) {
  const { waiting, onForce } = useContext(WaitingContext);
  const [asked, setAsked] = useState(false);
  const entry = waiting.find((m) => m.id === item.key);
  const delivery = entry ? 'steering' : item.delivery;
  if (!delivery) return null;
  const forcing = asked || Boolean(entry?.forcing);
  return (
    <div className="mt-1 flex flex-wrap items-center justify-end gap-x-2 gap-y-1 text-xs text-faint">
      <span className="flex items-center gap-1" role="status">
        <Clock className="h-3 w-3 shrink-0" aria-hidden />
        {delivery === 'sending' ? 'Sending' : delivery === 'queued' ? 'Queued' : 'Waiting for the current step to finish'}
      </span>
      {entry?.can_force && onForce && (
        <button
          type="button"
          disabled={forcing}
          onClick={() => {
            if (onForce(item.key)) setAsked(true);
          }}
          title="Stops what is running and delivers your waiting messages"
          className="inline-flex min-h-[28px] items-center gap-1 rounded-md border border-border bg-surface px-2 font-medium text-muted transition-colors hover:border-fg/30 hover:text-fg disabled:cursor-default disabled:opacity-60 touch:min-h-[44px] touch:px-3"
        >
          <Zap className="h-3 w-3 shrink-0" aria-hidden />
          {forcing ? 'Interrupting…' : 'Interrupt and send now'}
        </button>
      )}
    </div>
  );
}
