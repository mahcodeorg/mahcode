import { clsx } from 'clsx';
import { ChevronRight } from 'lucide-react';
import { useId, useState } from 'react';
import type { BotContextChange, BotContextItem } from '../../../../api/botContext';
import { Button } from '../../../ui/primitives';
import { ACTION_LABELS, SECTION_LABELS, TRIGGER_LABELS, timeAgo } from './contextText';

const flags = (item: BotContextItem) =>
  [SECTION_LABELS[item.section], item.status, item.pinned ? 'pinned' : null].filter(Boolean).join(', ');

/** What moved besides the text: "active → done", "unpinned". */
function moved(before: BotContextItem | null, after: BotContextItem | null): string {
  if (!before || !after) return '';
  return [
    before.status !== after.status ? `${before.status} → ${after.status}` : null,
    before.section !== after.section ? `${SECTION_LABELS[before.section]} → ${SECTION_LABELS[after.section]}` : null,
    before.pinned !== after.pinned ? (after.pinned ? 'pinned' : 'unpinned') : null,
  ]
    .filter(Boolean)
    .join(' · ');
}

function Side({ label, item }: { label: string; item: BotContextItem }) {
  return (
    <p className="break-words text-xs">
      <span className="text-faint">{label}: </span>
      <span className="whitespace-pre-wrap text-muted">{item.text}</span>
      <span className="text-faint">{` (${flags(item)})`}</span>
    </p>
  );
}

/** One change: short until tapped, with Undo always in reach. */
export function ContextChangeEntry({
  change,
  now,
  busy,
  error,
  onUndo,
}: {
  change: BotContextChange;
  now: number;
  busy: boolean;
  error: string | null;
  onUndo: () => void;
}) {
  const [open, setOpen] = useState(false);
  const detailId = useId();
  const { before, after } = change;
  const item = after ?? before;
  const rewritten = before && after && before.text !== after.text;
  const note = moved(before, after);
  const undo = !change.undone && change.action !== 'undo';
  return (
    <li className="relative rounded-lg bg-fg/[0.025] ring-1 ring-fg/[0.06]" data-hold data-change-id={change.id}>
      <button
        type="button"
        aria-expanded={open}
        aria-controls={open ? detailId : undefined}
        onClick={() => setOpen((v) => !v)}
        className="block w-full rounded-lg p-2.5 text-left"
      >
        <span className={clsx('flex min-h-[36px] items-start gap-1.5 text-xs text-fg', (undo || change.undone) && 'pr-[4.5rem]')}>
          <ChevronRight className={clsx('mt-px h-3.5 w-3.5 shrink-0 text-faint transition-transform', open && 'rotate-90')} aria-hidden />
          <span className="min-w-0">
            <span className="font-medium">{ACTION_LABELS[change.action] ?? change.action}</span>
            <span className="text-faint">
              {` by ${change.actor === 'user' ? 'you' : 'the bot'} · ${TRIGGER_LABELS[change.trigger] ?? change.trigger} · ${timeAgo(change.created_at, now)}`}
            </span>
          </span>
        </span>
        {item && !(open && rewritten) ? (
          <span className={clsx('mt-1 whitespace-pre-wrap break-words text-[13px] leading-snug text-muted', open ? 'block' : 'line-clamp-2')}>
            {item.text}
          </span>
        ) : null}
        {note ? <span className="mt-1 block text-xs text-faint">{note}</span> : null}
      </button>
      {change.undone ? (
        <span className="absolute right-2.5 top-2.5 text-xs text-faint">Undone</span>
      ) : undo ? (
        <Button className="absolute right-1.5 top-1.5 min-h-[44px] px-3 text-xs" disabled={busy} onClick={onUndo}>
          Undo
        </Button>
      ) : null}
      {open ? (
        <div id={detailId} className="space-y-1.5 px-2.5 pb-2.5">
          {rewritten ? (
            <>
              <Side label="Before" item={before} />
              <Side label="After" item={after} />
            </>
          ) : item ? (
            <p className="text-xs text-faint">{flags(item)}</p>
          ) : null}
          {change.quote ? (
            <blockquote className="whitespace-pre-wrap break-words border-l-2 border-border pl-2 text-xs text-faint">
              {change.quote}
            </blockquote>
          ) : null}
        </div>
      ) : null}
      {error ? (
        <p role="alert" className="px-2.5 pb-2.5 text-xs text-danger">
          {error}
        </p>
      ) : null}
    </li>
  );
}
