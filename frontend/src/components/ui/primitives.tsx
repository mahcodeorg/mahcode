import { clsx } from 'clsx';
import { Loader2 } from 'lucide-react';
import type { ButtonHTMLAttributes, ComponentPropsWithRef, ReactNode } from 'react';
import type { SessionStatus } from '../../api/types';

type Variant = 'primary' | 'secondary' | 'ghost' | 'danger';

const VARIANTS: Record<Variant, string> = {
  primary: 'bg-accent text-accent-fg hover:bg-accent/90 disabled:bg-accent/50',
  secondary: 'border border-border bg-surface text-fg hover:bg-raised disabled:opacity-50',
  ghost: 'text-muted hover:bg-raised hover:text-fg disabled:opacity-40',
  danger: 'bg-danger text-accent-fg hover:bg-danger/90 disabled:opacity-50',
};

export function Button({
  variant = 'secondary',
  className,
  children,
  ...props
}: ButtonHTMLAttributes<HTMLButtonElement> & { variant?: Variant }) {
  return (
    <button
      type="button"
      className={clsx(
        'inline-flex min-h-[44px] items-center justify-center gap-2 rounded-lg px-4 text-sm font-medium transition-colors disabled:cursor-not-allowed',
        VARIANTS[variant],
        className,
      )}
      {...props}
    >
      {children}
    </button>
  );
}

export function IconButton({
  label,
  className,
  children,
  ...props
}: ComponentPropsWithRef<'button'> & { label: string; children: ReactNode }) {
  return (
    <button
      type="button"
      aria-label={label}
      title={label}
      className={clsx(
        'inline-flex h-11 w-11 shrink-0 items-center justify-center rounded-lg text-muted transition-colors hover:bg-raised hover:text-fg disabled:opacity-40',
        className,
      )}
      {...props}
    >
      {children}
    </button>
  );
}

export function Spinner({ className }: { className?: string }) {
  return <Loader2 className={clsx('h-4 w-4 animate-spin', className)} aria-hidden />;
}

const STATUS_COLOR: Record<SessionStatus, string> = {
  running: 'bg-accent pulse-dot',
  idle: 'bg-faint/60',
  completed: 'bg-success',
  faulted: 'bg-danger',
};

export function StatusDot({ status, className }: { status: SessionStatus; className?: string }) {
  return (
    <span
      className={clsx('inline-block h-2 w-2 shrink-0 rounded-full', STATUS_COLOR[status], className)}
      role="img"
      aria-label={status}
      title={status}
    />
  );
}

export function Field({ label, hint, children }: { label: string; hint?: string; children: ReactNode }) {
  return (
    <label className="block">
      <span className="mb-1.5 block text-sm font-medium text-fg">{label}</span>
      {children}
      {hint && <span className="mt-1 block text-xs text-muted">{hint}</span>}
    </label>
  );
}

export const inputClass =
  'w-full min-h-[44px] rounded-lg border border-border bg-surface px-3 text-[16px] text-fg placeholder:text-faint focus:border-accent focus:outline-none sm:text-[15px]';
