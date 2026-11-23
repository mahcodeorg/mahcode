import { clsx } from 'clsx';
import { Archive, ArchiveRestore, CalendarClock, MoreHorizontal, Pin } from 'lucide-react';
import { memo, useEffect, useRef, useState, type KeyboardEvent, type MouseEvent, type PointerEvent, type ReactNode } from 'react';
import type { SessionRecord } from '../../../api/types';
import { compactTime, sessionTitle } from '../../../lib/sessionLabels';
import { EngineIcon, externalEngine } from '../../ui/EngineIcon';
import { Spinner } from '../../ui/primitives';
import type { RowHandlers } from './rowHandlers';
import { DeleteSessionDialog, SessionMenu } from './SessionMenu';

const LONG_PRESS_MS = 500;

export const SessionRow = memo(function SessionRow({
  session,
  active,
  selected = false,
  selectedCount = 0,
  onRowClick,
  onBulkDelete,
  handlers,
  suffix,
  dimmed,
  indent = true,
}: {
  session: SessionRecord;
  active: boolean;
  selected?: boolean;
  selectedCount?: number;
  onRowClick?: (id: string, event: MouseEvent) => void;
  onBulkDelete?: () => void;
  handlers: RowHandlers;
  /** Subtle trailing label, e.g. the project name in Pinned/search lists. */
  suffix?: string;
  dimmed?: boolean;
  indent?: boolean;
}) {
  const [menuOpen, setMenuOpen] = useState(false);
  const [renaming, setRenaming] = useState(false);
  const [confirmDelete, setConfirmDelete] = useState(false);
  const moreRef = useRef<HTMLButtonElement>(null);
  const pressTimer = useRef<ReturnType<typeof setTimeout> | null>(null);
  const longPressed = useRef(false);

  useEffect(() => () => clearPress(), []);

  function clearPress() {
    if (pressTimer.current) clearTimeout(pressTimer.current);
    pressTimer.current = null;
  }

  const onPointerDown = (event: PointerEvent) => {
    longPressed.current = false;
    if (event.pointerType !== 'touch') return;
    clearPress();
    pressTimer.current = setTimeout(() => {
      longPressed.current = true;
      setMenuOpen(true);
    }, LONG_PRESS_MS);
  };

  const unread = handlers.isUnread(session);
  const pinned = !!session.pinned_at;
  const archived = !!session.archived_at;
  const running = session.status === 'running';

  let status: ReactNode = <span className="tabular-nums">{compactTime(session.updated_at)}</span>;
  if (running) {
    status = (
      <span className="inline-flex items-center rounded-full bg-accent/12 px-1.5 py-0.5 text-accent" role="img" aria-label="Running">
        <Spinner className="h-3 w-3 text-accent" />
      </span>
    );
  } else if (session.status === 'faulted') {
    status = (
      <span className="rounded bg-danger/12 px-1.5 py-0.5 text-[10px] font-medium text-danger" role="img" aria-label="Faulted" title="Faulted">
        Error
      </span>
    );
  } else if (unread) {
    status = (
      <span className="rounded-full bg-accent/15 px-1.5 py-0.5 text-[10px] font-medium text-accent" role="img" aria-label="Unread">
        New
      </span>
    );
  }

  return (
    <li className="group/row relative">
      <div
        className={clsx(
          'relative flex items-center rounded-md transition-colors',
          selected
            ? 'bg-accent/15 ring-1 ring-inset ring-accent/50'
            : active
              ? 'bg-raised'
              : menuOpen
                ? 'bg-raised/60'
                : 'hover:bg-raised/60',
          dimmed && 'opacity-60',
        )}
      >
        {renaming ? (
          <RenameInput
            initial={session.title ?? ''}
            indent={indent}
            onDone={(title) => {
              setRenaming(false);
              if (title !== null) handlers.rename(session, title);
            }}
          />
        ) : (
          <button
            type="button"
            onClick={(event) => {
              if (longPressed.current) {
                event.preventDefault();
                longPressed.current = false;
                return;
              }
              if (onRowClick) onRowClick(session.id, event);
              else handlers.select(session.id);
            }}
            onPointerDown={onPointerDown}
            onPointerUp={clearPress}
            onPointerMove={clearPress}
            onPointerCancel={clearPress}
            onContextMenu={(event) => {
              event.preventDefault();
              clearPress();
              setMenuOpen(true);
            }}
            aria-current={active ? 'page' : undefined}
            className={clsx(
              'flex min-h-[40px] min-w-0 flex-1 select-none items-center gap-2 rounded-md pr-2.5 text-left can-hover:min-h-[30px]',
              indent ? 'pl-9' : 'pl-4',
              'touch:pr-11 can-hover:group-focus-within/row:pr-[84px] can-hover:group-hover/row:pr-[84px]',
              menuOpen && 'can-hover:pr-[84px]',
            )}
          >
            {session.automation_id && <AutomationBadge name={handlers.automationName?.(session.automation_id)} />}
            <EngineIcon
              engine={externalEngine(session.agent, session.selected_model, session.title)}
              className="h-3.5 w-3.5 shrink-0 self-center"
            />
            <span className="flex min-w-0 flex-1 items-baseline gap-1.5">
              <span className={clsx('truncate text-[13px]', active || unread ? 'text-fg' : 'text-fg/85', unread && 'font-medium')}>
                {sessionTitle(session.title)}
              </span>
              {suffix && <span className="max-w-[45%] shrink-0 truncate text-[12px] text-faint">{suffix}</span>}
            </span>
            <span
              className={clsx(
                'flex shrink-0 items-center text-[12px] text-faint',
                'can-hover:group-focus-within/row:hidden can-hover:group-hover/row:hidden',
                menuOpen && 'can-hover:hidden',
              )}
            >
              {status}
            </span>
          </button>
        )}
        {!renaming && (
          <div
            className={clsx(
              'absolute right-1 top-1/2 flex -translate-y-1/2 items-center gap-0.5',
              'can-hover:opacity-0 can-hover:group-focus-within/row:opacity-100 can-hover:group-hover/row:opacity-100',
              menuOpen && 'can-hover:opacity-100',
            )}
          >
            <RowAction label={archived ? 'Unarchive' : 'Archive'} onClick={() => handlers.toggleArchive(session)} className="touch:hidden">
              {archived ? <ArchiveRestore className="h-3.5 w-3.5" /> : <Archive className="h-3.5 w-3.5" />}
            </RowAction>
            <RowAction label={pinned ? 'Unpin' : 'Pin'} onClick={() => handlers.togglePin(session)} className="touch:hidden" pressed={pinned}>
              <Pin className={clsx('h-3.5 w-3.5', pinned && 'fill-current text-accent')} />
            </RowAction>
            <RowAction label="More actions" onClick={() => setMenuOpen((open) => !open)} buttonRef={moreRef} expanded={menuOpen}>
              <MoreHorizontal className="h-4 w-4" />
            </RowAction>
          </div>
        )}
      </div>
      {menuOpen && (
        <SessionMenu
          session={session}
          anchorRef={moreRef}
          unread={unread}
          selectedCount={selected ? selectedCount : undefined}
          handlers={handlers}
          onClose={() => setMenuOpen(false)}
          onRename={() => setRenaming(true)}
          onDelete={() => {
            if (selected && selectedCount > 1 && onBulkDelete) onBulkDelete();
            else setConfirmDelete(true);
          }}
        />
      )}
      {confirmDelete && (
        <DeleteSessionDialog
          session={session}
          onCancel={() => setConfirmDelete(false)}
          onConfirm={() => {
            setConfirmDelete(false);
            handlers.remove(session);
          }}
        />
      )}
    </li>
  );
});

/** Small clock glyph on sessions started by an automation run. */
function AutomationBadge({ name }: { name?: string }) {
  const label = name ? `Run of ${name}` : 'Started by an automation';
  return (
    <span className="-mr-0.5 flex shrink-0 self-center text-faint" role="img" aria-label={label} title={label}>
      <CalendarClock className="h-3.5 w-3.5" aria-hidden />
    </span>
  );
}

function RowAction({
  label,
  onClick,
  children,
  className,
  pressed,
  expanded,
  buttonRef,
}: {
  label: string;
  onClick: () => void;
  children: ReactNode;
  className?: string;
  pressed?: boolean;
  expanded?: boolean;
  buttonRef?: React.Ref<HTMLButtonElement>;
}) {
  return (
    <button
      ref={buttonRef}
      type="button"
      aria-label={label}
      title={label}
      aria-pressed={pressed}
      aria-haspopup={expanded === undefined ? undefined : 'menu'}
      aria-expanded={expanded}
      onClick={(event) => {
        event.stopPropagation();
        onClick();
      }}
      className={clsx(
        'inline-flex h-9 w-9 items-center justify-center rounded-md text-muted transition-colors hover:bg-border/60 hover:text-fg can-hover:h-6 can-hover:w-6',
        className,
      )}
    >
      {children}
    </button>
  );
}

function RenameInput({ initial, indent, onDone }: { initial: string; indent: boolean; onDone: (title: string | null) => void }) {
  const [value, setValue] = useState(initial);
  const done = useRef(false);
  const ref = useRef<HTMLInputElement>(null);

  useEffect(() => {
    ref.current?.focus();
    ref.current?.select();
  }, []);

  const finish = (title: string | null) => {
    if (done.current) return;
    done.current = true;
    onDone(title);
  };

  const onKeyDown = (event: KeyboardEvent<HTMLInputElement>) => {
    if (event.key === 'Enter') {
      event.preventDefault();
      finish(value);
    } else if (event.key === 'Escape') {
      event.preventDefault();
      event.stopPropagation();
      finish(null);
    }
  };

  return (
    <div className={clsx('flex min-h-[40px] flex-1 items-center pr-1 can-hover:min-h-[30px]', indent ? 'pl-7' : 'pl-2')}>
      <input
        ref={ref}
        value={value}
        onChange={(e) => setValue(e.target.value)}
        onKeyDown={onKeyDown}
        onBlur={() => finish(value)}
        aria-label="Session title"
        className="h-7 w-full rounded-md border border-accent bg-bg px-2 text-[16px] text-fg focus:outline-none sm:text-[13px]"
      />
    </div>
  );
}
