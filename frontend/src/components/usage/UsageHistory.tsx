import { useEffect, useRef, type KeyboardEvent } from 'react';
import { clsx } from 'clsx';
import { X } from 'lucide-react';
import type {
  ProviderUsage,
  UsageHistory as UsageHistoryData,
  UsageMode,
  UsageOverview,
  UsageProviderId,
} from '../../api/usage';
import { displayFraction, formatPercent, statusText } from './usageModel';
import { filterRange, historySummary, toChartPath } from './usageHistoryModel';
import {
  CHART_PLOT_H,
  CHART_PLOT_W,
  UsageHistoryChart,
} from './UsageHistoryChart';
import { UsageProviderMark } from './UsageRow';

const DAY_MS = 24 * 60 * 60 * 1000;

export interface UsageHistorySelection {
  provider: UsageProviderId;
  window: string;
}

export interface UsageHistoryProps {
  overview: UsageOverview;
  history: UsageHistoryData | null;
  loading?: boolean;
  error?: string | null;
  selection: UsageHistorySelection;
  range: 7 | 30;
  mode: UsageMode;
  nowMs?: number;
  timeZone?: string;
  onSelect: (sel: UsageHistorySelection) => void;
  onRangeChange: (r: 7 | 30) => void;
  onClose: () => void;
}

/** Keyboard handler for the usage history dialog: `Escape` closes the dialog. */
export function handleUsageHistoryKeyDown(
  e: Pick<KeyboardEvent<HTMLDivElement>, 'key' | 'preventDefault'>,
  onClose: () => void,
): void {
  if (e.key === 'Escape') {
    e.preventDefault();
    onClose();
  }
}

function findWindowLabel(
  overview: UsageOverview,
  selection: UsageHistorySelection,
): { providerLabel: string; windowLabel: string } {
  const provider = overview.providers.find((p) => p.id === selection.provider);
  if (!provider) {
    return { providerLabel: selection.provider, windowLabel: selection.window };
  }
  for (const group of provider.groups) {
    const win = group.windows.find((w) => w.id === selection.window);
    if (win) {
      return { providerLabel: provider.label, windowLabel: win.label };
    }
  }
  return { providerLabel: provider.label, windowLabel: selection.window };
}

function ProviderWindowList({
  providers,
  selection,
  mode,
  onSelect,
}: {
  providers: readonly ProviderUsage[];
  selection: UsageHistorySelection;
  mode: UsageMode;
  onSelect: (sel: UsageHistorySelection) => void;
}) {
  return (
    <div className="flex flex-col gap-3">
      {providers.map((provider) => {
        const hasWindows = provider.groups.some((g) => g.windows.length > 0);
        return (
          <div key={provider.id} className="flex flex-col gap-1">
            <div className="flex items-center justify-between gap-2 px-2 py-1 text-xs">
              <span className="flex min-w-0 items-center gap-1.5 font-semibold text-fg">
                <UsageProviderMark id={provider.id} />
                <span className="truncate">{provider.label}</span>
              </span>
              {!hasWindows && (
                <span
                  className={clsx(
                    'shrink-0 text-[11px]',
                    provider.status === 'refresh_failed' ? 'text-danger' : 'text-muted',
                  )}
                >
                  {statusText(provider.status)}
                </span>
              )}
            </div>

            {provider.groups.map((group) => {
              if (group.windows.length === 0) return null;
              return (
                <div key={group.label} className="flex flex-col gap-0.5">
                  {provider.groups.length > 1 && (
                    <div className="px-2 pt-0.5 text-[10px] font-medium uppercase tracking-wide text-muted">
                      {group.label}
                    </div>
                  )}
                  {group.windows.map((win) => {
                    const selected =
                      selection.provider === provider.id && selection.window === win.id;
                    const shown = displayFraction(win.used_fraction, mode);
                    return (
                      <button
                        key={`${group.label}-${win.id}`}
                        type="button"
                        data-provider-id={provider.id}
                        data-window-id={win.id}
                        aria-current={selected ? 'true' : undefined}
                        onClick={() => onSelect({ provider: provider.id, window: win.id })}
                        className={clsx(
                          'flex w-full items-center justify-between gap-2 rounded-lg px-2.5 py-1.5 text-left text-xs transition-colors',
                          selected
                            ? 'bg-fg/10 font-medium text-fg'
                            : 'text-muted hover:bg-fg/5 hover:text-fg',
                        )}
                      >
                        <span className="truncate">{win.label}</span>
                        <span className="shrink-0 tabular-nums">{formatPercent(shown)}</span>
                      </button>
                    );
                  })}
                </div>
              );
            })}
          </div>
        );
      })}
    </div>
  );
}

function UsageHistoryCloseButton({ onClose }: { onClose: () => void }) {
  const ref = useRef<HTMLButtonElement | null>(null);

  useEffect(() => {
    if (typeof document === 'undefined') return;
    const prev = document.activeElement as HTMLElement | null;
    ref.current?.focus();
    return () => {
      prev?.focus?.();
    };
  }, []);

  return (
    <button
      ref={ref}
      type="button"
      aria-label="Close"
      onClick={onClose}
      className="rounded-md p-1 text-muted transition hover:bg-fg/10 hover:text-fg"
    >
      <X className="h-4 w-4" aria-hidden />
    </button>
  );
}

export function UsageHistory({
  overview,
  history,
  loading = false,
  error = null,
  selection,
  range,
  mode,
  nowMs = Date.now(),
  timeZone,
  onSelect,
  onRangeChange,
  onClose,
}: UsageHistoryProps) {
  const fromMs = nowMs - range * DAY_MS;
  const filteredPoints = history ? filterRange(history.points, range, nowMs) : [];
  const chart = toChartPath(filteredPoints, {
    width: CHART_PLOT_W,
    height: CHART_PLOT_H,
    mode,
    fromMs,
    toMs: nowMs,
  });
  const summary = historySummary(filteredPoints);
  const { providerLabel, windowLabel } = findWindowLabel(overview, selection);

  const latestText =
    summary.latest !== null ? formatPercent(displayFraction(summary.latest, mode)) : '—';
  const peakText =
    summary.peak !== null ? formatPercent(displayFraction(summary.peak, mode)) : '—';
  const avgText =
    summary.average !== null ? formatPercent(displayFraction(summary.average, mode)) : '—';

  const chartAriaLabel = `Usage history for ${providerLabel} ${windowLabel}: latest ${latestText}, peak ${peakText}`;

  return (
    <div
      role="dialog"
      aria-modal="true"
      aria-label="Usage history"
      onClick={onClose}
      onKeyDown={(e) => handleUsageHistoryKeyDown(e, onClose)}
      className="fixed inset-0 z-50 flex items-start justify-center bg-black/40 px-4 pt-[10vh]"
    >
      <div
        onClick={(e) => e.stopPropagation()}
        className="w-full max-w-3xl overflow-hidden rounded-xl border border-border bg-surface shadow-2xl"
      >
        <div className="flex items-center justify-between border-b border-border px-4 py-3">
          <h2 className="text-[14px] font-semibold text-fg">Usage details &amp; history</h2>
          <UsageHistoryCloseButton onClose={onClose} />
        </div>

        <div className="grid grid-cols-1 md:grid-cols-[220px_1fr]">
          <aside className="max-h-[420px] overflow-y-auto border-b border-border p-3 md:border-b-0 md:border-r">
            <ProviderWindowList
              providers={overview.providers}
              selection={selection}
              mode={mode}
              onSelect={onSelect}
            />
          </aside>

          <section className="flex flex-col gap-4 p-4">
            <div className="flex items-center justify-between gap-2">
              <div className="min-w-0 text-[13px]">
                <span className="font-semibold text-fg">{providerLabel}</span>
                <span className="text-muted"> · {windowLabel}</span>
              </div>

              <div
                role="group"
                aria-label="Time range"
                className="inline-flex rounded-lg border border-border bg-fg/5 p-0.5 text-xs"
              >
                {([7, 30] as const).map((days) => (
                  <button
                    key={days}
                    type="button"
                    data-range={days}
                    aria-pressed={range === days}
                    onClick={() => onRangeChange(days)}
                    className={clsx(
                      'rounded-md px-2.5 py-1 font-medium transition-colors',
                      range === days
                        ? 'bg-surface text-fg shadow-sm'
                        : 'text-muted hover:text-fg',
                    )}
                  >
                    {days}d
                  </button>
                ))}
              </div>
            </div>

            {loading ? (
              <div
                aria-busy="true"
                aria-label="Loading usage history"
                className="flex h-56 flex-col justify-between rounded-lg border border-border bg-fg/5 p-4"
              >
                <div className="h-4 w-1/3 animate-pulse rounded bg-fg/10" />
                <div className="h-28 w-full animate-pulse rounded bg-fg/10" />
                <div className="h-3 w-1/2 animate-pulse rounded bg-fg/10" />
              </div>
            ) : error ? (
              <div
                role="alert"
                className="flex h-56 items-center justify-center rounded-lg border border-danger/30 bg-danger/10 px-4 text-center text-xs text-danger"
              >
                {error}
              </div>
            ) : chart.points.length === 0 ? (
              <div className="flex h-56 items-center justify-center rounded-lg border border-border bg-fg/5 px-4 text-center text-xs text-muted">
                No samples yet for this window
              </div>
            ) : (
              <UsageHistoryChart
                points={chart.points}
                d={chart.d}
                areaD={chart.areaD}
                mode={mode}
                fromMs={fromMs}
                toMs={nowMs}
                ariaLabel={chartAriaLabel}
                timeZone={timeZone}
              />
            )}

            <div className="grid grid-cols-3 gap-2 border-t border-border pt-3 text-xs">
              <div>
                <div className="text-muted">Latest</div>
                <div className="mt-0.5 font-semibold tabular-nums text-fg">{latestText}</div>
              </div>
              <div>
                <div className="text-muted">{mode === 'left' ? 'Min left' : 'Peak'}</div>
                <div className="mt-0.5 font-semibold tabular-nums text-fg">{peakText}</div>
              </div>
              <div>
                <div className="text-muted">Average</div>
                <div className="mt-0.5 font-semibold tabular-nums text-fg">{avgText}</div>
              </div>
            </div>
          </section>
        </div>
      </div>
    </div>
  );
}
