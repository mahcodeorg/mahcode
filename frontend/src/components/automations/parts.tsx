import { clsx } from 'clsx';
import { CalendarClock, Copy, Folder, Menu as MenuIcon, MoreHorizontal, PanelLeftOpen, Pencil, Play, Trash2 } from 'lucide-react';
import { useRef, useState, type ReactNode, type RefObject } from 'react';
import type { Automation, AutomationRun, RunStatus } from '../../api/automationTypes';
import { UPDATE_DAEMON_MESSAGE } from '../../lib/automations/errors';
import { Menu, MenuItem, MenuSeparator } from '../ui/Menu';
import { Button, IconButton } from '../ui/primitives';
import { Sheet } from '../ui/Sheet';

/** Centered content column shared by the list and detail pages. */
export const PAGE_COLUMN = 'mx-auto w-full max-w-3xl px-4 py-5 sm:px-6';

/** Header/content widths: list and detail pages, or the narrower editor. */
const HEADER_COLUMN = { page: 'max-w-3xl', form: 'max-w-2xl' } as const;

/**
 * Top bar of the Automations pane (mirrors the session header). Its row sits
 * in the same centered column as the page content so the title lines up with
 * the cards; the title truncates and the actions never shrink.
 */
export function PaneHeader({
  title,
  subtitle,
  onOpenMenu,
  onExpandSidebar,
  leading,
  actions,
  width = 'page',
}: {
  title: ReactNode;
  subtitle?: ReactNode;
  onOpenMenu: () => void;
  onExpandSidebar?: () => void;
  leading?: ReactNode;
  actions?: ReactNode;
  width?: keyof typeof HEADER_COLUMN;
}) {
  return (
    <header className="pt-safe relative z-header shrink-0 border-b border-border bg-bg">
      <div className={clsx('mx-auto flex min-h-[56px] w-full min-w-0 items-center gap-1 pl-2 pr-4 sm:pl-4 sm:pr-6', HEADER_COLUMN[width])}>
        <IconButton label="Open menu" onClick={onOpenMenu} className="lg:hidden">
          <MenuIcon className="h-5 w-5" />
        </IconButton>
        {onExpandSidebar && (
          <IconButton label="Show sidebar" onClick={onExpandSidebar} className="hidden lg:inline-flex">
            <PanelLeftOpen className="h-5 w-5" />
          </IconButton>
        )}
        {leading}
        <div className="min-w-0 flex-1 px-2">
          <h1 className="truncate text-[15px] font-semibold">{title}</h1>
          {subtitle && <div className="truncate text-xs text-muted">{subtitle}</div>}
        </div>
        {actions && <div className="flex shrink-0 items-center gap-1">{actions}</div>}
      </div>
    </header>
  );
}

const STATUS: Record<RunStatus, { label: string; className: string; dot: string }> = {
  succeeded: { label: 'Succeeded', className: 'text-success bg-success/10', dot: 'bg-success' },
  failed: { label: 'Failed', className: 'text-danger bg-danger/10', dot: 'bg-danger' },
  running: { label: 'Running', className: 'text-accent bg-accent/10', dot: 'bg-accent pulse-dot' },
  skipped: { label: 'Skipped', className: 'text-muted bg-raised', dot: 'bg-faint' },
};

export function runStatusLabel(status: RunStatus): string {
  return STATUS[status]?.label ?? status;
}

/** Status pill; a link to the run's session when it has one. */
export function RunStatusPill({ run, onOpenSession }: { run: AutomationRun; onOpenSession?: (id: string) => void }) {
  const style = STATUS[run.status] ?? STATUS.skipped;
  const content = (
    <>
      <span className={clsx('h-1.5 w-1.5 shrink-0 rounded-full', style.dot)} aria-hidden />
      {style.label}
    </>
  );
  const className = clsx('inline-flex h-[22px] shrink-0 items-center gap-1.5 rounded-full px-2 text-[12px] font-medium', style.className);
  if (run.session_id && onOpenSession) {
    const id = run.session_id;
    return (
      <button
        type="button"
        className={clsx(className, 'hover:underline')}
        title={run.error ?? 'Open this run’s session'}
        aria-label={`Last run ${style.label.toLowerCase()} — open session`}
        onClick={(event) => {
          event.stopPropagation();
          onOpenSession(id);
        }}
      >
        {content}
      </button>
    );
  }
  return (
    <span className={className} title={run.error ?? undefined}>
      {content}
    </span>
  );
}

export function ProjectChip({ name }: { name: string }) {
  return (
    <span className="inline-flex h-[22px] min-w-0 max-w-[180px] items-center gap-1 rounded-md bg-raised px-1.5 text-[12px] text-muted">
      <Folder className="h-3 w-3 shrink-0" aria-hidden />
      <span className="truncate">{name}</span>
    </span>
  );
}

export interface AutomationActions {
  run: (automation: Automation) => void;
  edit: (automation: Automation) => void;
  duplicate: (automation: Automation) => void;
  remove: (automation: Automation) => void;
}

export function AutomationMenu({
  automation,
  anchorRef,
  actions,
  onClose,
}: {
  automation: Automation;
  anchorRef: RefObject<HTMLElement | null>;
  actions: AutomationActions;
  onClose: () => void;
}) {
  const pick = (action: (a: Automation) => void) => () => {
    onClose();
    action(automation);
  };
  return (
    <Menu anchorRef={anchorRef} onClose={onClose} label={`${automation.name} actions`} width={200}>
      <MenuItem icon={<Play className="h-4 w-4" />} onSelect={pick(actions.run)}>
        Run now
      </MenuItem>
      <MenuItem icon={<Pencil className="h-4 w-4" />} onSelect={pick(actions.edit)}>
        Edit
      </MenuItem>
      <MenuItem icon={<Copy className="h-4 w-4" />} onSelect={pick(actions.duplicate)}>
        Duplicate
      </MenuItem>
      <MenuSeparator />
      <MenuItem danger icon={<Trash2 className="h-4 w-4" />} onSelect={pick(actions.remove)}>
        Delete…
      </MenuItem>
    </Menu>
  );
}

/** "…" button that opens the automation's action menu. */
export function AutomationMenuButton({
  automation,
  actions,
  onOpenChange,
}: {
  automation: Automation;
  actions: AutomationActions;
  onOpenChange?: (open: boolean) => void;
}) {
  const [open, setOpen] = useState(false);
  const ref = useRef<HTMLButtonElement>(null);
  const change = (next: boolean) => {
    setOpen(next);
    onOpenChange?.(next);
  };
  return (
    <>
      <button
        ref={ref}
        type="button"
        aria-label={`${automation.name} actions`}
        title="More actions"
        aria-haspopup="menu"
        aria-expanded={open}
        onClick={() => change(!open)}
        className="inline-flex h-9 w-9 shrink-0 items-center justify-center rounded-md text-muted transition-colors hover:bg-raised hover:text-fg can-hover:h-8 can-hover:w-8"
      >
        <MoreHorizontal className="h-4 w-4" />
      </button>
      {open && <AutomationMenu automation={automation} anchorRef={ref} actions={actions} onClose={() => change(false)} />}
    </>
  );
}

export function DeleteAutomationDialog({ automation, onCancel, onConfirm }: { automation: Automation; onCancel: () => void; onConfirm: () => void }) {
  return (
    <Sheet
      title="Delete automation"
      onClose={onCancel}
      footer={
        <div className="flex justify-end gap-2">
          <Button variant="ghost" onClick={onCancel}>
            Cancel
          </Button>
          <Button variant="danger" onClick={onConfirm} autoFocus>
            <Trash2 className="h-4 w-4" /> Delete
          </Button>
        </div>
      }
    >
      <p className="text-sm">
        Delete <span className="font-medium">&lsquo;{automation.name}&rsquo;</span>? Future runs stop. Sessions created by earlier runs stay in{' '}
        {automation.project_name}.
      </p>
    </Sheet>
  );
}

export function UnsupportedNotice() {
  return (
    <div className="mx-auto flex max-w-md flex-1 flex-col items-center justify-center gap-3 px-6 py-16 text-center">
      <span className="flex h-11 w-11 items-center justify-center rounded-xl bg-raised text-muted">
        <CalendarClock className="h-5 w-5" aria-hidden />
      </span>
      <p className="text-[15px] font-medium">{UPDATE_DAEMON_MESSAGE}</p>
      <p className="text-sm text-muted">This mahcode daemon does not support scheduled runs yet. Update and restart it, then come back here.</p>
    </div>
  );
}
