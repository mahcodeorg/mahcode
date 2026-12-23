import { clsx } from 'clsx';
import { ChevronRight, Clock, RefreshCw } from 'lucide-react';
import type { ProviderUsage, UsageMode, UsageProviderId } from '../../api/usage';
import { ProviderIcon } from '../session/ModelPickerPanels';
import type { QuotaMeterTone } from '../shell/quotaMeter';
import {
  displayFraction,
  formatPercent,
  groupSummary,
  headlineWindow,
  resetIn,
  rowTone,
  statusText,
} from './usageModel';

export const TONE_BG: Record<QuotaMeterTone, string> = {
  ok: 'bg-accent',
  warn: 'bg-warn',
  danger: 'bg-danger',
};

export function UsageProviderMark({ id }: { id: UsageProviderId }) {
  const key = id === 'claude' ? 'claude-code' : id;
  return <ProviderIcon provider={key} className="h-4 w-4 shrink-0" />;
}

function ThinBar({
  usedFraction,
  shownFraction,
  label,
}: {
  usedFraction: number;
  shownFraction: number;
  label: string;
}) {
  const tone = rowTone(usedFraction);
  const widthPct = Math.round(Math.min(1, Math.max(0, shownFraction)) * 100);
  return (
    <span
      role="progressbar"
      aria-label={label}
      aria-valuenow={widthPct}
      aria-valuemin={0}
      aria-valuemax={100}
      className="inline-flex h-1.5 w-11 shrink-0 overflow-hidden rounded-full bg-fg/10"
    >
      <span
        style={{ width: `${widthPct}%` }}
        className={clsx('h-full rounded-full transition-[width] duration-200', TONE_BG[tone])}
      />
    </span>
  );
}

export interface UsageRowProps {
  provider: ProviderUsage;
  mode: UsageMode;
  nowMs?: number;
  refreshing?: boolean;
  focused?: boolean;
  variant?: 'popover' | 'sheet';
  onFocus?: () => void;
  onHover?: (id: UsageProviderId) => void;
  onRefresh: (id: UsageProviderId) => void;
  onOpenDetails: (id: UsageProviderId) => void;
  rowRef?: (el: HTMLDivElement | null) => void;
}

export function UsageRow({
  provider,
  mode,
  nowMs,
  refreshing = false,
  focused = false,
  variant = 'popover',
  onFocus,
  onHover,
  onRefresh,
  onOpenDetails,
  rowRef,
}: UsageRowProps) {
  const headline = headlineWindow(provider);
  const groups = groupSummary(provider, mode);
  const hasData = (provider.status === 'ok' || provider.status === 'stale') && headline !== null;
  const reset = hasData ? resetIn(headline.resets_at, nowMs) : null;
  const shown = hasData ? displayFraction(headline.used_fraction, mode) : 0;
  const emptyStatusLabel =
    provider.status === 'ok' || provider.status === 'stale'
      ? 'No data'
      : statusText(provider.status);

  return (
    <div
      role="none"
      className={clsx(
        'group flex items-center gap-1 rounded-lg transition-colors',
        focused ? 'bg-fg/[0.08]' : 'hover:bg-fg/[0.06] focus-within:bg-fg/[0.08]',
      )}
    >
      <div
        ref={rowRef}
        role="menuitem"
        tabIndex={focused ? 0 : -1}
        data-provider-id={provider.id}
        aria-keyshortcuts={provider.can_refresh ? 'R' : undefined}
        onFocus={onFocus}
        onMouseEnter={() => onHover?.(provider.id)}
        onClick={() => onOpenDetails(provider.id)}
        onKeyDown={(e) => {
          if ((e.key === 'r' || e.key === 'R') && provider.can_refresh && !refreshing) {
            e.preventDefault();
            e.stopPropagation();
            onRefresh(provider.id);
          }
        }}
        className={clsx(
          'flex min-w-0 flex-1 cursor-pointer items-center justify-between gap-3 rounded-lg px-2.5 py-2 text-[13px] outline-none',
          variant === 'sheet' && 'min-h-[44px]',
        )}
      >
        <div className="flex shrink-0 items-center gap-2">
          <UsageProviderMark id={provider.id} />
          <span className="whitespace-nowrap font-medium text-fg">{provider.label}</span>
          {provider.plan && (
            <span className="shrink-0 text-xs text-muted">· {provider.plan}</span>
          )}
          {provider.status === 'stale' && hasData && (
            <span
              title={provider.message ?? 'Stale'}
              className="inline-flex shrink-0 items-center gap-0.5 rounded bg-fg/10 px-1 py-0.5 text-[10px] font-medium text-muted"
            >
              <Clock className="h-2.5 w-2.5" aria-hidden />
              <span>stale</span>
            </span>
          )}
        </div>

        <div className="flex min-w-0 items-center justify-end gap-2.5">
          {!hasData ? (
            <span
              className={clsx(
                'text-xs',
                provider.status === 'refresh_failed' ? 'text-danger' : 'text-muted',
              )}
            >
              {emptyStatusLabel}
            </span>
          ) : groups.length > 1 ? (
            <span className="flex min-w-0 items-center gap-1.5 text-xs tabular-nums text-fg">
              {groups.map((g, idx) => (
                <span key={g.label} className="inline-flex min-w-0 items-center gap-1.5">
                  {idx > 0 && <span className="shrink-0 text-muted">·</span>}
                  <span className="max-w-[120px] truncate text-muted">{g.label}</span>
                  {idx === groups.length - 1 && (
                    <ThinBar
                      usedFraction={g.usedFraction}
                      shownFraction={g.displayFraction}
                      label={`${provider.label} ${g.label}`}
                    />
                  )}
                  <span className="shrink-0 font-medium text-fg">{g.percent}</span>
                </span>
              ))}
            </span>
          ) : (
            <span className="flex shrink-0 items-center gap-2.5 text-xs tabular-nums">
              {reset && <span className="text-muted">{reset}</span>}
              <ThinBar
                usedFraction={headline.used_fraction}
                shownFraction={shown}
                label={`${provider.label} usage`}
              />
              <span className="w-8 text-right font-medium text-fg">{formatPercent(shown)}</span>
            </span>
          )}
          <ChevronRight className="h-3.5 w-3.5 shrink-0 text-muted" aria-hidden />
        </div>
      </div>

      {provider.can_refresh && (
        <button
          type="button"
          tabIndex={-1}
          aria-label={`Refresh ${provider.label}`}
          disabled={refreshing}
          onClick={(e) => {
            e.stopPropagation();
            onRefresh(provider.id);
          }}
          className={clsx(
            'mr-1.5 inline-flex shrink-0 items-center justify-center rounded text-muted transition hover:bg-fg/10 hover:text-fg disabled:opacity-50',
            variant === 'sheet' ? 'min-h-[44px] min-w-[44px]' : 'h-6 w-6',
            provider.status === 'ok' && !refreshing && 'opacity-0 group-hover:opacity-100',
          )}
        >
          <RefreshCw className={clsx('h-3 w-3', refreshing && 'animate-spin')} />
        </button>
      )}
    </div>
  );
}
