import { clsx } from 'clsx';
import { useRef, type KeyboardEvent } from 'react';

/**
 * Segmented control with radio-group semantics: one tab stop, arrow keys
 * move and select (roving tabindex). Scrolls horizontally on narrow screens.
 */
export function Segmented<T extends string>({
  options,
  value,
  onChange,
  label,
  className,
  wrap,
}: {
  options: { id: T; label: string }[];
  value: T;
  onChange: (value: T) => void;
  label: string;
  className?: string;
  /** Three-column grid on phones instead of horizontal scrolling. */
  wrap?: boolean;
}) {
  const ref = useRef<HTMLDivElement>(null);
  const onKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    const delta = event.key === 'ArrowRight' || event.key === 'ArrowDown' ? 1 : event.key === 'ArrowLeft' || event.key === 'ArrowUp' ? -1 : 0;
    if (!delta) return;
    event.preventDefault();
    const index = options.findIndex((o) => o.id === value);
    const next = options[(index + delta + options.length) % options.length]!;
    onChange(next.id);
    requestAnimationFrame(() => ref.current?.querySelector<HTMLElement>(`[data-id="${next.id}"]`)?.focus());
  };
  return (
    <div
      ref={ref}
      role="radiogroup"
      aria-label={label}
      onKeyDown={onKeyDown}
      className={clsx(
        'max-w-full gap-0.5 rounded-lg bg-raised p-0.5',
        wrap ? 'grid grid-cols-3 sm:flex' : 'scroll-thin flex overflow-x-auto',
        className,
      )}
    >
      {options.map((option) => {
        const selected = option.id === value;
        return (
          <button
            key={option.id}
            type="button"
            role="radio"
            data-id={option.id}
            aria-checked={selected}
            tabIndex={selected ? 0 : -1}
            onClick={() => onChange(option.id)}
            className={clsx(
              'min-h-[36px] shrink-0 whitespace-nowrap rounded-md px-3 text-[13px] transition-colors can-hover:min-h-[30px]',
              selected ? 'bg-surface font-medium text-fg shadow-sm' : 'text-muted hover:text-fg',
            )}
          >
            {option.label}
          </button>
        );
      })}
    </div>
  );
}

/** Small toggle chip (day pickers, presets). */
export function Chip({
  selected,
  onClick,
  children,
  label,
  role = 'checkbox',
}: {
  selected: boolean;
  onClick: () => void;
  children: React.ReactNode;
  label?: string;
  role?: 'checkbox' | 'radio' | 'button';
}) {
  return (
    <button
      type="button"
      role={role === 'button' ? undefined : role}
      aria-checked={role === 'button' ? undefined : selected}
      aria-pressed={role === 'button' ? selected : undefined}
      aria-label={label}
      onClick={onClick}
      className={clsx(
        'inline-flex min-h-[36px] min-w-[44px] items-center justify-center rounded-md border px-2.5 text-[13px] transition-colors can-hover:min-h-[30px]',
        selected ? 'border-accent/50 bg-accent/10 font-medium text-fg' : 'border-border text-muted hover:bg-raised hover:text-fg',
      )}
    >
      {children}
    </button>
  );
}
