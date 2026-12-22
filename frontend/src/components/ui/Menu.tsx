import { clsx } from 'clsx';
import { Check } from 'lucide-react';
import { useEffect, useRef, type KeyboardEvent, type ReactNode, type RefObject } from 'react';
import { Popover } from './Popover';

/**
 * Action menu in the portal Popover. Focuses the first item on open; arrow
 * keys / Home / End move focus; Esc (handled by Popover) closes and returns
 * focus to the anchor.
 */
export function Menu({
  anchorRef,
  onClose,
  label,
  width = 224,
  align = 'end',
  children,
}: {
  anchorRef: RefObject<HTMLElement | null>;
  onClose: () => void;
  label: string;
  width?: number;
  align?: 'start' | 'end';
  children: ReactNode;
}) {
  const listRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    // The Popover is hidden until it has measured its anchor; focus once visible.
    const frame = requestAnimationFrame(() => listRef.current?.querySelector<HTMLElement>('[role^="menuitem"]')?.focus());
    return () => cancelAnimationFrame(frame);
  }, []);

  const onKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    const items = Array.from(listRef.current?.querySelectorAll<HTMLElement>('[role^="menuitem"]:not([disabled])') ?? []);
    if (items.length === 0) return;
    const index = items.indexOf(document.activeElement as HTMLElement);
    let next = -1;
    if (event.key === 'ArrowDown') next = (index + 1) % items.length;
    else if (event.key === 'ArrowUp') next = (index - 1 + items.length) % items.length;
    else if (event.key === 'Home') next = 0;
    else if (event.key === 'End') next = items.length - 1;
    else if (event.key === 'Tab') {
      event.preventDefault();
      onClose();
      anchorRef.current?.focus();
      return;
    }
    if (next < 0) return;
    event.preventDefault();
    items[next]?.focus();
  };

  return (
    <Popover anchorRef={anchorRef} onClose={onClose} side="down" align={align} width={width} label={label} radius="menu">
      <div ref={listRef} role="menu" aria-label={label} className="scroll-thin overflow-y-auto p-1" onKeyDown={onKeyDown}>
        {children}
      </div>
    </Popover>
  );
}

export function MenuItem({
  icon,
  children,
  onSelect,
  danger,
  checked,
  disabled,
  title,
}: {
  icon?: ReactNode;
  children: ReactNode;
  onSelect: () => void;
  danger?: boolean;
  /** When defined, renders as a checkable item. */
  checked?: boolean;
  disabled?: boolean;
  title?: string;
}) {
  return (
    <button
      type="button"
      role={checked === undefined ? 'menuitem' : 'menuitemcheckbox'}
      aria-checked={checked}
      disabled={disabled}
      title={title}
      onClick={disabled ? undefined : onSelect}
      className={clsx(
        'flex min-h-[44px] w-full items-center gap-2.5 rounded-lg px-2.5 text-left text-sm outline-none transition-colors sm:min-h-[34px]',
        disabled
          ? 'cursor-not-allowed opacity-50'
          : 'hover:bg-raised focus-visible:bg-raised focus-visible:outline-none',
        danger ? 'text-danger' : 'text-fg',
      )}
    >
      <span className={clsx('flex h-4 w-4 shrink-0 items-center justify-center', danger ? 'text-danger' : 'text-muted')}>
        {checked === undefined ? icon : checked ? <Check className="h-4 w-4" /> : null}
      </span>
      <span className="min-w-0 flex-1 truncate">{children}</span>
    </button>
  );
}

export function MenuSeparator() {
  return <div role="separator" className="mx-1 my-1 h-px bg-border" />;
}

export function MenuLabel({ children }: { children: ReactNode }) {
  return <div className="px-2.5 pb-1 pt-1.5 text-xs font-medium text-faint">{children}</div>;
}
