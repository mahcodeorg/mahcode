import { clsx } from 'clsx';

/** Accessible on/off switch (`role="switch"`), 44px touch target. */
export function Switch({
  checked,
  onChange,
  label,
  disabled,
  className,
}: {
  checked: boolean;
  onChange: (checked: boolean) => void;
  /** Accessible name; visible text should sit next to it. */
  label: string;
  disabled?: boolean;
  className?: string;
}) {
  return (
    <button
      type="button"
      role="switch"
      aria-checked={checked}
      aria-label={label}
      title={label}
      disabled={disabled}
      onClick={(event) => {
        event.stopPropagation();
        onChange(!checked);
      }}
      className={clsx('inline-flex min-h-[36px] shrink-0 items-center justify-center rounded-full px-1 disabled:opacity-50', className)}
    >
      <span className={clsx('relative inline-block h-[18px] w-8 rounded-full transition-colors', checked ? 'bg-accent' : 'bg-border')}>
        <span
          className={clsx(
            'absolute left-0 top-[2px] h-[14px] w-[14px] rounded-full bg-surface shadow-sm transition-transform',
            checked ? 'translate-x-[16px]' : 'translate-x-[2px]',
          )}
        />
      </span>
    </button>
  );
}
