import { useNow } from '../../../../lib/useNow';
import { BookText, ChevronRight } from 'lucide-react';
import type { BotContextHandle } from '../../../../session/useBotContext';
import { historyText, plural, timeAgo } from './contextText';

/**
 * The Overview's entry to a bot's Context page. A running update is shown by
 * [`BotContextUpdateCard`], so this row does not repeat its progress.
 */
export function BotContextRow({ context, onOpen }: { context: BotContextHandle; onOpen?: () => void }) {
  const now = useNow();
  const { data, error } = context;
  const active = data?.items.filter((item) => item.status === 'active').length ?? 0;
  const failure = data?.updating ? error : (data?.last_error ?? error);
  return (
    <section aria-label="Bot context" className="px-2 py-1">
      <button
        type="button"
        onClick={onOpen}
        aria-label="Open Bot Context"
        className="group block w-full rounded-lg px-0.5 py-1 text-left transition-colors hover:bg-fg/[0.05] focus-visible:bg-fg/[0.07] focus-visible:outline-none"
      >
        <span className="flex items-center gap-2 text-[11px] font-semibold uppercase tracking-wider text-faint">
          <BookText className="h-3.5 w-3.5 text-muted" aria-hidden />
          <span className="flex-1">Bot Context</span>
          <ChevronRight className="h-3.5 w-3.5" aria-hidden />
        </span>
        <span className="mt-1 block text-[12px] text-muted">
          {data
            ? `${plural(active, 'active item')} · ${data.updated_at === null ? 'never updated' : `updated ${timeAgo(data.updated_at, now)}`}`
            : error
              ? 'Unavailable'
              : 'Loading…'}
        </span>
        {data?.building ? (
          <span className="mt-0.5 block text-[11px] text-accent">
            Reading history for the first time. The bot gets the page when done.
            {historyText(data.read_messages, data.total_messages)
              ? ` ${historyText(data.read_messages, data.total_messages)}.`
              : ''}
          </span>
        ) : null}
        {data && !data.updating && data.pending_messages > 0 ? (
          <span className="mt-0.5 block text-[11px] text-faint">
            {plural(data.pending_messages, 'new message')} not processed yet
          </span>
        ) : null}
        {failure ? <span className="mt-0.5 line-clamp-2 break-words text-[11px] text-danger">{failure}</span> : null}
      </button>
    </section>
  );
}
