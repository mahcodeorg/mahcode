import { clsx } from 'clsx';
import { useId, type ReactNode } from 'react';

/** A radio option as a card. Detail text and links sit beside the label, not inside it. */
export function ChoiceCard({
  name,
  checked,
  disabled = false,
  onSelect,
  title,
  badge,
  children,
}: {
  name: string;
  checked: boolean;
  disabled?: boolean;
  onSelect: () => void;
  title: ReactNode;
  badge?: ReactNode;
  children?: ReactNode;
}) {
  const id = useId();
  return (
    <div
      className={clsx(
        'rounded-xl border bg-surface px-3 py-2 transition-colors has-[:focus-visible]:ring-2 has-[:focus-visible]:ring-accent motion-reduce:transition-none',
        checked ? 'border-accent bg-accent/5' : 'border-border',
        !checked && !disabled && 'hover:bg-raised',
      )}
    >
      <label className={clsx('flex min-h-[28px] items-center gap-2.5', disabled ? 'cursor-default' : 'cursor-pointer')}>
        <input
          type="radio"
          name={name}
          checked={checked}
          disabled={disabled}
          onChange={onSelect}
          aria-describedby={children ? id : undefined}
          className="h-4 w-4 shrink-0 accent-[rgb(var(--accent))]"
        />
        <span className="min-w-0 flex-1 text-sm font-medium text-fg">{title}</span>
        {badge}
      </label>
      {children && (
        <div id={id} className="space-y-1 pl-[26px] text-xs leading-relaxed text-muted">
          {children}
        </div>
      )}
    </div>
  );
}

export function ExternalLink({ href, children }: { href: string; children: ReactNode }) {
  return (
    <a href={href} target="_blank" rel="noreferrer" className="text-accent underline underline-offset-2">
      {children}
    </a>
  );
}
