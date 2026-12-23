import type { KeyboardEvent } from 'react';
import { clsx } from 'clsx';
import { ArrowUpDown, RefreshCw } from 'lucide-react';
import type { ProviderUsage, UsageMode, UsageProviderId } from '../../api/usage';
import {
  displayFraction,
  formatPercent,
  resetIn,
  rowTone,
  statusText,
  updatedLabel,
} from './usageModel';
import { TONE_BG, UsageProviderMark } from './UsageRow';

export interface UsageDetailCardProps {
  provider: ProviderUsage;
  mode: UsageMode;
  nowMs?: number;
  refreshing?: boolean;
  variant?: 'popover' | 'sheet';
  onRefresh: (id: UsageProviderId) => void;
  onModeChange: (mode: UsageMode) => void;
  onBack: () => void;
}

/** Keyboard handler for the detail card: `ArrowLeft` or `Escape` closes the card. */
export function handleDetailCardKeyDown(
  e: Pick<KeyboardEvent<HTMLDivElement>, 'key' | 'preventDefault' | 'stopPropagation'>,
  onBack: () => void,
): void {
  if (e.key === 'ArrowLeft' || e.key === 'Escape') {
    e.preventDefault();
    e.stopPropagation();
    onBack();
  }
}

export function UsageDetailCard({
  provider,
  mode,
  nowMs,
  refreshing = false,
  variant = 'popover',
  onRefresh,
  onModeChange,
  onBack,
}: UsageDetailCardProps) {
  const updated = updatedLabel(provider.fetched_at, nowMs);
  const nextMode: UsageMode = mode === 'used' ? 'left' : 'used';
  const modeTooltip = mode === 'used' ? 'Show remaining usage' : 'Show used usage';

  return (
    <div
      role="region"
      aria-label={`${provider.label} usage details`}
      tabIndex={-1}
      onKeyDown={(e) => handleDetailCardKeyDown(e, onBack)}
      className={clsx(
        'overflow-hidden outline-none',
        variant === 'sheet'
          ? 'w-full'
          : 'w-[300px] shrink-0 rounded-xl border border-border bg-surface shadow-2xl',
      )}
    >
      <div className="flex items-center justify-between gap-2 border-b border-border/60 px-3.5 py-2.5">
        <div className="flex min-w-0 items-center gap-2 text-[13px]">
          <UsageProviderMark id={provider.id} />
          <span className="truncate font-semibold text-fg">{provider.label}</span>
          {provider.plan && (
            <span className="shrink-0 text-xs text-muted">· {provider.plan}</span>
          )}
        </div>
        <div className="flex shrink-0 items-center gap-1.5 text-xs text-muted">
          {updated && <span>{updated}</span>}
          {provider.can_refresh && (
            <button
              type="button"
              aria-label={`Refresh ${provider.label}`}
              disabled={refreshing}
              onClick={() => onRefresh(provider.id)}
              className="inline-flex h-6 w-6 items-center justify-center rounded-md text-muted transition hover:bg-fg/10 hover:text-fg disabled:opacity-50"
            >
              <RefreshCw className={clsx('h-3.5 w-3.5', refreshing && 'animate-spin')} />
            </button>
          )}
        </div>
      </div>

      <div className="flex flex-col gap-2.5 p-3">
        {provider.status !== 'ok' && (
          <div className="rounded-lg border border-border/60 bg-fg/[0.03] px-3 py-2 text-xs">
            <div
              className={clsx(
                'font-medium',
                provider.status === 'refresh_failed' ? 'text-danger' : 'text-fg',
              )}
            >
              {statusText(provider.status)}
            </div>
            {provider.message && (
              <div className="mt-0.5 text-muted">{provider.message}</div>
            )}
          </div>
        )}

        {provider.groups.length === 0 && (
          <div className="flex justify-end">
            <button
              type="button"
              title={modeTooltip}
              aria-label={modeTooltip}
              onClick={() => onModeChange(nextMode)}
              className={clsx(
                'inline-flex items-center gap-1.5 rounded-lg border border-border/60 bg-fg/[0.04] px-2.5 py-1 text-xs font-medium text-fg transition hover:bg-fg/[0.08]',
                variant === 'sheet' && 'min-h-[44px] px-3.5',
              )}
            >
              <span>{mode === 'used' ? 'Used' : 'Left'}</span>
              <ArrowUpDown className="h-3 w-3 text-muted" aria-hidden />
            </button>
          </div>
        )}

        {provider.groups.map((group, groupIdx) => (
          <div
            key={group.label}
            className="flex flex-col gap-2.5 rounded-lg border border-border/60 bg-fg/[0.02] p-3"
          >
            <div className="flex items-center justify-between gap-2">
              <div className="text-[13px] font-semibold text-fg">{group.label}</div>
              {groupIdx === 0 && (
                <button
                  type="button"
                  title={modeTooltip}
                  aria-label={modeTooltip}
                  onClick={() => onModeChange(nextMode)}
                  className={clsx(
                    'inline-flex items-center gap-1.5 rounded-lg border border-border/60 bg-fg/[0.04] px-2.5 py-1 text-xs font-medium text-fg transition hover:bg-fg/[0.08]',
                    variant === 'sheet' && 'min-h-[44px] px-3.5',
                  )}
                >
                  <span>{mode === 'used' ? 'Used' : 'Left'}</span>
                  <ArrowUpDown className="h-3 w-3 text-muted" aria-hidden />
                </button>
              )}
            </div>
            {group.windows.map((win) => {
              const reset = resetIn(win.resets_at, nowMs);
              const shown = displayFraction(win.used_fraction, mode);
              const widthPct = Math.round(Math.min(1, Math.max(0, shown)) * 100);
              const tone = rowTone(win.used_fraction);
              return (
                <div key={win.id} className="flex flex-col gap-1">
                  <div className="flex items-baseline justify-between gap-2 text-xs">
                    <span className="flex min-w-0 items-center gap-1.5">
                      <span className="font-medium text-fg">{win.label}</span>
                      {reset && (
                        <span className="truncate text-muted">
                          · {reset === 'now' ? 'resetting now' : `resets in ${reset}`}
                        </span>
                      )}
                      {win.multiplier && (
                        <span className="shrink-0 rounded bg-accent/15 px-1 text-[10px] font-semibold leading-[14px] text-accent">
                          {win.multiplier}
                        </span>
                      )}
                    </span>
                    <span className="shrink-0 font-medium tabular-nums text-fg">
                      {formatPercent(shown)}
                    </span>
                  </div>
                  <div
                    role="progressbar"
                    aria-label={`${group.label} ${win.label}`}
                    aria-valuenow={widthPct}
                    aria-valuemin={0}
                    aria-valuemax={100}
                    className="h-1.5 w-full overflow-hidden rounded-full bg-fg/10"
                  >
                    <div
                      style={{ width: `${widthPct}%` }}
                      className={clsx(
                        'h-full rounded-full transition-[width] duration-200',
                        TONE_BG[tone],
                      )}
                    />
                  </div>
                </div>
              );
            })}
          </div>
        ))}
      </div>
    </div>
  );
}
