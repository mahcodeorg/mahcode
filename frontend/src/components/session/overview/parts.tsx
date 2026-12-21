import { clsx } from 'clsx';
import { ChevronRight } from 'lucide-react';
import type { ReactNode } from 'react';

/**
 * One Overview row: grey icon, label, inline meta, optional disclosure
 * chevron. Renders a button when `onClick` is set, a plain row otherwise.
 */
export function OverviewRow({
  icon,
  label,
  meta,
  onClick,
  expanded,
  disabled,
  title,
}: {
  icon: ReactNode;
  label: string;
  meta?: ReactNode;
  onClick?: () => void;
  /** Defined for disclosure rows: shows a chevron rotated when open. */
  expanded?: boolean;
  disabled?: boolean;
  title?: string;
}) {
  const body = (
    <>
      <span className="flex h-4 w-4 shrink-0 items-center justify-center text-muted">{icon}</span>
      <span className="shrink-0 text-fg">{label}</span>
      <span className="flex min-w-0 flex-1 items-center gap-1.5 truncate text-xs">{meta}</span>
      {expanded !== undefined && (
        <ChevronRight className={clsx('h-3.5 w-3.5 shrink-0 text-faint transition-transform', expanded && 'rotate-90')} aria-hidden />
      )}
    </>
  );
  const base = 'flex h-8 touch:h-10 w-full items-center gap-2.5 rounded-lg px-2.5 text-left';
  if (!onClick) return <div className={base}>{body}</div>;
  return (
    <button
      type="button"
      onClick={onClick}
      disabled={disabled}
      aria-expanded={expanded}
      title={title}
      className={clsx(base, 'transition-colors hover:bg-fg/[0.05] focus-visible:bg-fg/[0.07] focus-visible:outline-none disabled:cursor-default disabled:hover:bg-transparent')}
    >
      {body}
    </button>
  );
}

export function DiffMeta({ added, removed }: { added: number; removed: number }) {
  return (
    <span className="tabular-nums">
      <span className="text-success">+{added}</span> <span className="text-danger">−{removed}</span>
    </span>
  );
}
