import { clsx } from 'clsx';
import { ChevronRight, Plus } from 'lucide-react';

export interface SectionAddAction {
  label: string;
  disabled?: boolean;
  onAdd: () => void;
}

/**
 * Quiet uppercase label above a sidebar list. With `onToggle` the label
 * collapses its section; with `add` a "+" sits at the right edge.
 */
export function SectionHeading({
  label,
  open = true,
  onToggle,
  add,
}: {
  label: string;
  open?: boolean;
  onToggle?: () => void;
  add?: SectionAddAction;
}) {
  const text = 'text-[10px] font-semibold uppercase tracking-[0.08em] text-faint';
  return (
    <div className="flex h-6 items-center justify-between gap-2 pl-2 pr-0.5" data-section-heading={label}>
      {onToggle ? (
        <button
          type="button"
          aria-expanded={open}
          onClick={onToggle}
          className={clsx(
            text,
            'flex h-full min-w-0 items-center gap-1 rounded transition-colors hover:text-fg focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/60',
          )}
        >
          {label}
          <ChevronRight size={11} aria-hidden className={clsx('project-chevron shrink-0', open && 'rotate-90')} />
        </button>
      ) : (
        <span className={text}>{label}</span>
      )}
      {add ? (
        <button
          type="button"
          aria-label={add.label}
          title={add.label}
          disabled={add.disabled}
          onClick={add.onAdd}
          className="flex h-6 w-6 shrink-0 items-center justify-center rounded text-faint transition-colors hover:bg-fg/10 hover:text-fg focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/60 disabled:cursor-not-allowed disabled:opacity-50 disabled:hover:bg-transparent disabled:hover:text-faint"
        >
          <Plus size={13} aria-hidden />
        </button>
      ) : null}
    </div>
  );
}
