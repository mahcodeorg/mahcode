import { clsx } from 'clsx';
import { CalendarClock, ChevronDown } from 'lucide-react';
import { useState, type MouseEvent } from 'react';
import type { ScheduledPing } from '../../lib/scheduledPing';
import { Markdown } from './Markdown';

export interface ScheduledPingCardProps {
  ping: ScheduledPing;
  time?: string | null;
  defaultExpanded?: boolean;
}

export function ScheduledPingCard({
  ping,
  time,
  defaultExpanded = false,
}: ScheduledPingCardProps) {
  const [expanded, setExpanded] = useState(defaultExpanded);
  const hasBody = ping.body.length > 0;

  const toggle = () => {
    if (hasBody) setExpanded((prev) => !prev);
  };

  const handleCardClick = (e: MouseEvent<HTMLDivElement>) => {
    if (!hasBody) return;
    const target = e.target as HTMLElement | null;
    if (target?.closest('a, button')) return;
    if (typeof window !== 'undefined' && window.getSelection()?.toString()) return;
    toggle();
  };

  return (
    <div
      data-testid="scheduled-ping-card"
      onClick={handleCardClick}
      className={clsx(
        'w-full overflow-hidden rounded-xl border border-unread/30 border-l-[3px] border-l-unread bg-panel text-left transition-colors',
        hasBody && 'cursor-pointer hover:border-unread/50',
      )}
    >
      <div className="flex flex-wrap items-center justify-between gap-x-2 gap-y-1.5 border-b border-unread/20 bg-unread/[0.06] px-3 py-2">
        <div className="flex min-w-0 flex-wrap items-center gap-x-2 gap-y-1">
          <span className="inline-flex shrink-0 items-center gap-1 rounded-full border border-unread/30 bg-unread/15 px-2 py-0.5 text-[11px] font-medium uppercase leading-4 tracking-wide text-unread">
            <CalendarClock className="h-3.5 w-3.5 shrink-0" aria-hidden />
            Scheduled ping
          </span>
          <span className="min-w-0 truncate text-[13px] font-semibold text-fg" title={ping.name}>
            {ping.name}
          </span>
        </div>

        {time && <span className="shrink-0 text-[11px] tabular-nums text-faint">{time}</span>}
      </div>

      {hasBody && (
        <>
          <div
            data-testid="scheduled-ping-body"
            className={clsx(
              'relative px-3.5 py-2.5 text-muted',
              !expanded && 'max-h-[100px] overflow-hidden',
            )}
          >
            <Markdown text={ping.body} className="text-[13.5px] leading-[1.55]" />
            {!expanded && (
              <div
                aria-hidden="true"
                className="pointer-events-none absolute inset-x-0 bottom-0 h-10 bg-gradient-to-t from-panel via-panel/80 to-transparent"
              />
            )}
          </div>

          <button
            type="button"
            onClick={toggle}
            aria-expanded={expanded}
            className="flex w-full items-center justify-between border-t border-unread/15 bg-unread/[0.04] px-3 py-1.5 text-[11px] font-medium text-muted transition-colors hover:bg-unread/[0.1] hover:text-fg"
          >
            <span>{expanded ? 'Collapse' : 'Show full prompt'}</span>
            <ChevronDown
              className={clsx('h-3.5 w-3.5 transition-transform', expanded && 'rotate-180')}
              aria-hidden
            />
          </button>
        </>
      )}
    </div>
  );
}
