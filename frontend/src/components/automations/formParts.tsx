import { clsx } from 'clsx';
import type { ReactNode } from 'react';
import { DAY_LONG, DAY_ORDER, DAY_PRESETS, DAY_SHORT, normalizeDays, sameDays, type DayPreset } from '../../lib/automations/days';
import { Chip } from '../ui/Segmented';

/** Compact form input look for the editor (16px on phones to avoid zoom); no width. */
export const fieldClass =
  'min-h-[40px] rounded-lg border border-border bg-surface px-3 text-[16px] text-fg placeholder:text-faint focus:border-accent focus:outline-none sm:text-[14px] can-hover:min-h-[36px]';

export function Section({ title, description, children }: { title: string; description?: string; children: ReactNode }) {
  return (
    <section className="rounded-xl border border-border bg-surface px-4 py-4 sm:px-5">
      <h2 className="text-[14px] font-semibold">{title}</h2>
      {description && <p className="mt-0.5 text-[12.5px] text-muted">{description}</p>}
      <div className="mt-3 space-y-4">{children}</div>
    </section>
  );
}

export function FieldRow({
  label,
  htmlFor,
  hint,
  error,
  children,
  className,
}: {
  label: string;
  htmlFor?: string;
  hint?: ReactNode;
  error?: string;
  children: ReactNode;
  className?: string;
}) {
  return (
    <div className={className}>
      {htmlFor ? (
        <label htmlFor={htmlFor} className="mb-1.5 block text-[13px] font-medium">
          {label}
        </label>
      ) : (
        <div className="mb-1.5 text-[13px] font-medium">{label}</div>
      )}
      {children}
      {error ? (
        <p className="mt-1 text-[12px] text-danger" role="alert">
          {error}
        </p>
      ) : (
        hint && <p className="mt-1 text-[12px] text-muted">{hint}</p>
      )}
    </div>
  );
}

const PRESET_LABELS: [DayPreset, string][] = [
  ['weekdays', 'Weekdays'],
  ['every', 'Every day'],
  ['weekends', 'Weekends'],
];

/** Mon..Sun chips plus Weekdays / Every day / Weekends presets. */
export function DayPicker({ days, onChange, label }: { days: number[]; onChange: (days: number[]) => void; label: string }) {
  const toggle = (day: number) => onChange(normalizeDays(days.includes(day) ? days.filter((d) => d !== day) : [...days, day]));
  return (
    <div className="space-y-2">
      <div className="flex flex-wrap gap-1" role="group" aria-label={label}>
        {DAY_ORDER.map((day) => (
          <Chip key={day} selected={days.includes(day)} onClick={() => toggle(day)} label={DAY_LONG[day]}>
            {DAY_SHORT[day]}
          </Chip>
        ))}
      </div>
      <div className="flex flex-wrap gap-1.5 text-[12px]">
        {PRESET_LABELS.map(([preset, text]) => {
          const active = sameDays(days, DAY_PRESETS[preset]);
          return (
            <button
              key={preset}
              type="button"
              aria-pressed={active}
              onClick={() => onChange([...DAY_PRESETS[preset]])}
              className={clsx(
                'min-h-[32px] rounded-md px-2 transition-colors can-hover:min-h-[24px]',
                active ? 'bg-raised font-medium text-fg' : 'text-muted hover:bg-raised hover:text-fg',
              )}
            >
              {text}
            </button>
          );
        })}
      </div>
    </div>
  );
}

/** Radio list for small enums (overlap, catch-up). */
export function RadioList<T extends string>({
  name,
  value,
  options,
  onChange,
  label,
}: {
  name: string;
  value: T;
  options: { id: T; label: string; hint?: string }[];
  onChange: (value: T) => void;
  label: string;
}) {
  return (
    <fieldset>
      <legend className="mb-1.5 text-[13px] font-medium">{label}</legend>
      <div className="space-y-1">
        {options.map((option) => (
          <label key={option.id} className="flex cursor-pointer items-start gap-2.5 rounded-lg px-1 py-1.5 hover:bg-raised/60">
            <input
              type="radio"
              name={name}
              checked={value === option.id}
              onChange={() => onChange(option.id)}
              className="mt-[3px] h-4 w-4 shrink-0 accent-[rgb(var(--accent))]"
            />
            <span className="text-[13px]">
              {option.label}
              {option.hint && <span className="block text-[12px] text-muted">{option.hint}</span>}
            </span>
          </label>
        ))}
      </div>
    </fieldset>
  );
}
