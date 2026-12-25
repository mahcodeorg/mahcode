import { clsx } from 'clsx';
import { ArrowDown, ArrowUp, SlidersHorizontal } from 'lucide-react';
import type { UsageMode, UsagePrefs } from '../../api/usage';
import { Switch } from '../ui/Switch';
import { UsageProviderMark } from './UsageRow';
import {
  moveProvider,
  resolveSettingsProviders,
  setMode,
  toggleHidden,
  type UsageSettingsProviderItem,
} from './usageSettingsModel';

export interface UsageSettingsProps {
  prefs: UsagePrefs;
  providers: readonly UsageSettingsProviderItem[];
  onChange: (next: UsagePrefs) => void;
}

const MODE_OPTIONS: { value: UsageMode; label: string }[] = [
  { value: 'used', label: 'Used' },
  { value: 'left', label: 'Left' },
];

export function UsageSettings({ prefs, providers, onChange }: UsageSettingsProps) {
  const ordered = resolveSettingsProviders(prefs.order, providers);
  const hiddenSet = new Set(prefs.hidden);

  return (
    <section className="space-y-3" aria-label="Usage panel">
      <h3 className="flex items-center gap-2 text-xs font-medium text-fg">
        <SlidersHorizontal className="h-3.5 w-3.5 text-muted" aria-hidden />
        <span>Usage panel</span>
      </h3>

      <div className="divide-y divide-border rounded-xl border border-border bg-bg/40">
        <div className="flex flex-col gap-2 p-3.5 sm:flex-row sm:items-center sm:justify-between">
          <div className="min-w-0">
            <div className="text-sm font-medium text-fg">Default mode</div>
            <div className="text-xs text-muted">
              Choose whether quota bars and percentages show usage consumed or remaining.
            </div>
          </div>

          <div
            role="radiogroup"
            aria-label="Default usage mode"
            className="inline-flex shrink-0 rounded-lg border border-border bg-fg/5 p-0.5 text-xs"
          >
            {MODE_OPTIONS.map((option) => {
              const selected = prefs.mode === option.value;
              return (
                <button
                  key={option.value}
                  type="button"
                  role="radio"
                  aria-checked={selected}
                  data-mode={option.value}
                  onClick={() => onChange(setMode(prefs, option.value))}
                  className={clsx(
                    'rounded-md px-3 py-1 font-medium transition-colors',
                    selected
                      ? 'bg-surface text-fg shadow-sm'
                      : 'text-muted hover:text-fg',
                  )}
                >
                  {option.label}
                </button>
              );
            })}
          </div>
        </div>

        <div className="divide-y divide-border/60">
          {ordered.map((provider, idx) => {
            const visible = !hiddenSet.has(provider.id);
            const isFirst = idx === 0;
            const isLast = idx === ordered.length - 1;
            return (
              <div
                key={provider.id}
                data-provider-id={provider.id}
                className="flex items-center justify-between gap-3 px-3.5 py-2.5"
              >
                <div className="flex min-w-0 items-center gap-2.5 max-md:flex-wrap max-md:gap-y-1">
                  <UsageProviderMark id={provider.id} />
                  <span className="truncate text-sm font-medium text-fg">
                    {provider.label}
                  </span>
                  {provider.status === 'not_configured' && (
                    <span className="shrink-0 rounded bg-fg/10 px-1.5 py-0.5 text-[10px] font-medium text-muted">
                      Not configured
                    </span>
                  )}
                </div>

                <div className="flex shrink-0 items-center gap-1">
                  <button
                    type="button"
                    aria-label={`Move ${provider.label} up`}
                    disabled={isFirst}
                    onClick={() => onChange(moveProvider(prefs, provider.id, -1))}
                    className="inline-flex h-7 w-7 max-md:h-9 max-md:w-9 items-center justify-center rounded-md text-muted transition hover:bg-fg/10 hover:text-fg disabled:cursor-not-allowed disabled:opacity-35"
                  >
                    <ArrowUp className="h-3.5 w-3.5" aria-hidden />
                  </button>
                  <button
                    type="button"
                    aria-label={`Move ${provider.label} down`}
                    disabled={isLast}
                    onClick={() => onChange(moveProvider(prefs, provider.id, 1))}
                    className="inline-flex h-7 w-7 max-md:h-9 max-md:w-9 items-center justify-center rounded-md text-muted transition hover:bg-fg/10 hover:text-fg disabled:cursor-not-allowed disabled:opacity-35"
                  >
                    <ArrowDown className="h-3.5 w-3.5" aria-hidden />
                  </button>
                  <Switch
                    checked={visible}
                    label={`Show ${provider.label}`}
                    onChange={() => onChange(toggleHidden(prefs, provider.id))}
                  />
                </div>
              </div>
            );
          })}
        </div>
      </div>
    </section>
  );
}
