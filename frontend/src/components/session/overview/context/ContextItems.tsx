import { useNow } from '../../../../lib/useNow';
import { clsx } from 'clsx';
import { ChevronRight, Pin } from 'lucide-react';
import { useState, type ReactNode } from 'react';
import { CONTEXT_SECTIONS, type BotContextItem, type PatchContextItem } from '../../../../api/botContext';
import { Button } from '../../../ui/primitives';
import { SECTION_LABELS, timeAgo } from './contextText';

export interface ItemActions {
  busy: boolean;
  onEdit: (item: BotContextItem) => void;
  onPatch: (item: BotContextItem, patch: PatchContextItem) => void;
  onDelete: (item: BotContextItem) => void;
}

const STATUS_LABELS = { archived: 'Archived', done: 'Done', outdated: 'Outdated' } as const;

const action =
  'inline-flex min-h-[36px] items-center rounded-md border border-border px-2.5 text-xs text-muted transition-colors hover:bg-raised hover:text-fg disabled:opacity-40';

function Badge({ children }: { children: ReactNode }) {
  return <span className="shrink-0 rounded bg-fg/10 px-1.5 text-[10px] font-medium leading-4 text-muted">{children}</span>;
}

function ItemRow({ item, actions }: { item: BotContextItem; actions: ItemActions }) {
  const now = useNow();
  const [open, setOpen] = useState(false);
  const [confirming, setConfirming] = useState(false);
  return (
    <li className="rounded-lg bg-fg/[0.025] ring-1 ring-fg/[0.06]" data-item-id={item.id}>
      <button
        type="button"
        aria-expanded={open}
        onClick={() => setOpen((v) => !v)}
        className="flex w-full items-start gap-2 px-2.5 py-2 text-left"
      >
        <ChevronRight className={clsx('mt-1 h-3.5 w-3.5 shrink-0 text-faint transition-transform', open && 'rotate-90')} aria-hidden />
        <span className={clsx('min-w-0 flex-1 whitespace-pre-wrap break-words text-[13px] leading-snug', item.status === 'active' ? 'text-fg' : 'text-muted')}>
          {item.text}
        </span>
        {item.pinned ? <Pin className="mt-0.5 h-3.5 w-3.5 shrink-0 text-accent" aria-label="Pinned" /> : null}
        {item.edited_by === 'user' ? <Badge>Edited by you</Badge> : null}
        {item.status !== 'active' ? <Badge>{STATUS_LABELS[item.status]}</Badge> : null}
      </button>
      {open ? (
        <div className="space-y-2 px-2.5 pb-2.5 pl-8">
          {item.source_quote ? (
            <blockquote className="whitespace-pre-wrap break-words border-l-2 border-border pl-2 text-xs text-muted">
              {item.source_quote}
            </blockquote>
          ) : (
            <p className="text-xs text-faint">No source quote.</p>
          )}
          <p className="text-[11px] text-faint">
            {item.confirmed_at === null ? 'Never confirmed' : `Last confirmed ${timeAgo(item.confirmed_at, now)}`}
            {` · updated ${timeAgo(item.updated_at, now)}`}
          </p>
          {confirming ? (
            <div role="group" aria-label="Confirm item deletion" className="flex flex-wrap items-center gap-2">
              <span className="text-xs text-fg">Delete this item?</span>
              <button type="button" className={action} onClick={() => setConfirming(false)}>
                Cancel
              </button>
              <button
                type="button"
                disabled={actions.busy}
                className={clsx(action, 'border-danger/40 bg-danger/10 text-danger hover:text-danger')}
                onClick={() => actions.onDelete(item)}
              >
                Confirm delete
              </button>
            </div>
          ) : (
            <div className="flex flex-wrap gap-1.5">
              <button type="button" className={action} disabled={actions.busy} onClick={() => actions.onEdit(item)}>
                Edit
              </button>
              <button type="button" className={action} disabled={actions.busy} onClick={() => actions.onPatch(item, { pinned: !item.pinned })}>
                {item.pinned ? 'Unpin' : 'Pin'}
              </button>
              <button
                type="button"
                className={action}
                disabled={actions.busy}
                onClick={() => actions.onPatch(item, { status: item.status === 'active' ? 'done' : 'active' })}
              >
                {item.status === 'active' ? 'Mark done' : item.status === 'archived' ? 'Restore' : 'Make active'}
              </button>
              <button type="button" className={action} disabled={actions.busy} onClick={() => setConfirming(true)}>
                Delete
              </button>
            </div>
          )}
        </div>
      ) : null}
    </li>
  );
}

const OLD_PAGE = 20;

/** Archived, Done and Outdated: closed by default, newest-updated first, a page at a time. */
function Collapsed({ label, items, actions }: { label: string; items: BotContextItem[]; actions: ItemActions }) {
  const [open, setOpen] = useState(false);
  const [shown, setShown] = useState(OLD_PAGE);
  if (items.length === 0) return null;
  // The payload lists oldest-created first, which also settles equal update times.
  const newest = [...items].reverse().sort((a, b) => b.updated_at - a.updated_at);
  return (
    <section aria-label={label}>
      <button
        type="button"
        aria-expanded={open}
        onClick={() => setOpen((v) => !v)}
        className="flex min-h-[44px] w-full items-center gap-1.5 text-left text-xs font-medium text-muted hover:text-fg"
      >
        <ChevronRight className={clsx('h-3.5 w-3.5 transition-transform', open && 'rotate-90')} aria-hidden />
        {label} ({items.length})
      </button>
      {open ? (
        <>
          <ul className="space-y-1.5">
            {newest.slice(0, shown).map((item) => (
              <ItemRow key={item.id} item={item} actions={actions} />
            ))}
          </ul>
          {items.length > shown ? (
            <Button className="mt-2 min-h-[44px] w-full" onClick={() => setShown((n) => n + OLD_PAGE)}>
              Show more ({items.length - shown} left)
            </Button>
          ) : null}
        </>
      ) : null}
    </section>
  );
}

export function ContextItems({ items, actions }: { items: BotContextItem[]; actions: ItemActions }) {
  const active = items.filter((item) => item.status === 'active');
  return (
    <div className="space-y-4">
      {active.length === 0 ? <p className="text-sm text-muted">No active items.</p> : null}
      {CONTEXT_SECTIONS.map((section) => {
        const own = active.filter((item) => item.section === section);
        if (own.length === 0) return null;
        return (
          <section key={section} aria-label={SECTION_LABELS[section]}>
            <h3 className="mb-1.5 text-[11px] font-semibold uppercase tracking-wider text-faint">{SECTION_LABELS[section]}</h3>
            <ul className="space-y-1.5">
              {own.map((item) => (
                <ItemRow key={item.id} item={item} actions={actions} />
              ))}
            </ul>
          </section>
        );
      })}
      <Collapsed label="Archived" items={items.filter((item) => item.status === 'archived')} actions={actions} />
      <Collapsed label="Done" items={items.filter((item) => item.status === 'done')} actions={actions} />
      <Collapsed label="Outdated" items={items.filter((item) => item.status === 'outdated')} actions={actions} />
    </div>
  );
}
