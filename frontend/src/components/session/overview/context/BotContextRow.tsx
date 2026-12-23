import { useNow } from '../../../../lib/useNow';
import { BookText, ChevronRight, Loader2 } from 'lucide-react';
import type { BotContextHandle } from '../../../../session/useBotContext';
import { historyText, plural, progressText, timeAgo } from './contextText';

/** The Overview's entry to a bot's Context page. */
export function BotContextRow({ context, onOpen }: { context: BotContextHandle; onOpen?: () => void }) {
  const now = useNow();
  const { data, error, progress } = context;
  const active = data?.items.filter((item) => item.status === 'active').length ?? 0;
  const retrying = Boolean(data?.updating && data.last_error);
  const failure = retrying ? error : (data?.last_error ?? error);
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
        {data?.updating ? (
          <span role="status" className="mt-0.5 flex items-center gap-1.5 text-[11px] text-accent">
            <Loader2 className="h-3 w-3 shrink-0 animate-spin" aria-hidden />
            {progressText(progress, 'Updating…')}
          </span>
        ) : data && data.pending_messages > 0 ? (
          <span className="mt-0.5 block text-[11px] text-faint">
            {plural(data.pending_messages, 'new message')} not processed yet
          </span>
        ) : null}
        {retrying ? (
          <span className="mt-0.5 block text-[11px] text-faint">Previous attempt failed, trying again.</span>
        ) : null}
        {failure ? <span className="mt-0.5 line-clamp-2 break-words text-[11px] text-danger">{failure}</span> : null}
      </button>
    </section>
  );
}
