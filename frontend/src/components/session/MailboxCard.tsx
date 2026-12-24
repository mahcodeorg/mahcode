import { clsx } from 'clsx';
import { ChevronDown, Mailbox } from 'lucide-react';
import { useState } from 'react';
import type { MailboxMessage } from '../../lib/mailboxMessage';

/**
 * A message from the bot's agent mailbox: what others added, as plain text
 * (it is untrusted), with the full message behind a toggle.
 */
export function MailboxCard({ message, time }: { message: MailboxMessage; time?: string | null }) {
  const [full, setFull] = useState(false);

  return (
    <div
      data-testid="mailbox-card"
      className="w-full overflow-hidden rounded-xl border border-unread/30 border-l-[3px] border-l-unread bg-panel text-left"
    >
      <div className="flex flex-wrap items-center justify-between gap-x-2 gap-y-1.5 border-b border-unread/20 bg-unread/[0.06] px-3 py-2">
        <div className="flex min-w-0 flex-wrap items-center gap-x-2 gap-y-1">
          <span className="inline-flex shrink-0 items-center gap-1 rounded-full border border-unread/30 bg-unread/15 px-2 py-0.5 text-[11px] font-medium uppercase leading-4 tracking-wide text-unread">
            <Mailbox className="h-3.5 w-3.5 shrink-0" aria-hidden />
            Agent mailbox
          </span>
          <span className="min-w-0 break-all text-[13px] font-semibold text-fg">{message.file}</span>
          <span className="text-[11px] text-faint">{message.branch}</span>
        </div>
        {time && <span className="shrink-0 text-[11px] tabular-nums text-faint">{time}</span>}
      </div>

      <div className="max-h-96 overflow-y-auto px-3.5 py-2.5">
        {full || message.entries.length === 0 ? (
          <div className="whitespace-pre-wrap break-words text-[13px] leading-[1.55] text-muted">
            {message.body}
          </div>
        ) : (
          <ul className="space-y-3">
            {message.entries.map((entry, index) => (
              <li key={index}>
                <div className="break-words text-[11.5px] text-faint">{entry.from}</div>
                {entry.rewrote && (
                  <div className="text-[11.5px] text-danger">Also changed or removed existing text.</div>
                )}
                <div className="mt-1 whitespace-pre-wrap break-words border-l-2 border-fg/10 pl-2.5 text-[13.5px] leading-[1.55] text-fg">
                  {entry.text.trim()}
                </div>
              </li>
            ))}
          </ul>
        )}
      </div>

      {message.entries.length > 0 && (
        <button
          type="button"
          onClick={() => setFull((value) => !value)}
          aria-expanded={full}
          className="flex w-full items-center justify-between border-t border-unread/15 bg-unread/[0.04] px-3 py-1.5 text-[11px] font-medium text-muted transition-colors hover:bg-unread/[0.1] hover:text-fg"
        >
          <span>{full ? 'Show entries only' : 'Show what the bot received'}</span>
          <ChevronDown className={clsx('h-3.5 w-3.5 transition-transform', full && 'rotate-180')} aria-hidden />
        </button>
      )}
    </div>
  );
}
