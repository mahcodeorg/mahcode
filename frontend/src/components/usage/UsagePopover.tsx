import { useEffect, useRef, useState, type KeyboardEvent } from 'react';
import { clsx } from 'clsx';
import { ChevronRight, RefreshCw, SlidersHorizontal } from 'lucide-react';
import type { UsageOverview, UsagePrefs, UsageProviderId } from '../../api/usage';
import { orderedProviders } from './usageModel';
import { UsageRow } from './UsageRow';

export interface UsagePopoverProps {
  overview: UsageOverview;
  prefs: UsagePrefs;
  nowMs?: number;
  refreshing?: Set<UsageProviderId> | boolean;
  variant?: 'popover' | 'sheet' | 'embedded';
  onRefreshAll: () => void;
  onRefresh: (id: UsageProviderId) => void;
  onOpenSettings: () => void;
  onOpenDetails: (id: UsageProviderId) => void;
  onHoverProvider?: (id: UsageProviderId) => void;
  onOpenHistory: () => void;
  onClose: () => void;
}

export interface PopoverKeyResult {
  nextIndex: number;
  action: 'focus' | 'details' | 'close' | 'none';
}

/** Extract the provider id when a keyboard event originates from a menuitem row. */
export function rowProviderIdFromTarget(target: EventTarget | null): UsageProviderId | null {
  const el = target as { closest?: (selector: string) => Element | null } | null;
  const row = el?.closest?.('[role="menuitem"][data-provider-id]');
  const id = row?.getAttribute?.('data-provider-id');
  return (id as UsageProviderId | null) ?? null;
}

/** Pure keyboard-navigation transition for the usage popover menu. */
export function resolvePopoverKey(
  key: string,
  currentIndex: number,
  rowCount: number,
): PopoverKeyResult {
  if (key === 'ArrowLeft' || key === 'Escape') {
    return { nextIndex: currentIndex, action: 'close' };
  }
  if (rowCount <= 0) {
    return { nextIndex: -1, action: 'none' };
  }
  if (key === 'ArrowDown') {
    const next = currentIndex < 0 ? 0 : (currentIndex + 1) % rowCount;
    return { nextIndex: next, action: 'focus' };
  }
  if (key === 'ArrowUp') {
    const next = currentIndex <= 0 ? rowCount - 1 : currentIndex - 1;
    return { nextIndex: next, action: 'focus' };
  }
  if (key === 'ArrowRight' || key === 'Enter') {
    const idx = currentIndex < 0 ? 0 : currentIndex;
    return { nextIndex: idx, action: 'details' };
  }
  return { nextIndex: currentIndex, action: 'none' };
}

export function handlePopoverKeyDown(
  e: Pick<KeyboardEvent<HTMLDivElement>, 'key' | 'target' | 'preventDefault'> & {
    stopPropagation?: () => void;
  },
  ctx: {
    activeIndex: number;
    rowCount: number;
    onFocusIndex: (index: number) => void;
    onOpenDetails: (id: UsageProviderId) => void;
    onClose: () => void;
  },
): void {
  const res = resolvePopoverKey(e.key, ctx.activeIndex, ctx.rowCount);
  if (res.action === 'none') return;
  if (res.action === 'details') {
    const targetId = rowProviderIdFromTarget(e.target);
    if (!targetId) return;
    e.preventDefault();
    ctx.onOpenDetails(targetId);
    return;
  }
  e.preventDefault();
  if (res.action === 'close') {
    if (e.key === 'Escape') {
      e.stopPropagation?.();
    }
    ctx.onClose();
    return;
  }
  if (res.action === 'focus') {
    ctx.onFocusIndex(res.nextIndex);
  }
}

/** Resolve the clamped active menuitem index for `rowCount` rows. */
export function resolveActiveRowIndex(focusedIndex: number, rowCount: number): number {
  return rowCount === 0 ? -1 : Math.max(0, Math.min(focusedIndex, rowCount - 1));
}

export function UsagePopover({
  overview,
  prefs,
  nowMs,
  refreshing = false,
  variant = 'popover',
  onRefreshAll,
  onRefresh,
  onOpenSettings,
  onOpenDetails,
  onHoverProvider,
  onOpenHistory,
  onClose,
}: UsagePopoverProps) {
  const providers = orderedProviders(overview, prefs);
  const [focusedIndex, setFocusedIndex] = useState<number>(providers.length > 0 ? 0 : -1);
  const rowRefs = useRef<(HTMLDivElement | null)[]>([]);
  const activeIndex = resolveActiveRowIndex(focusedIndex, providers.length);

  useEffect(() => {
    if (variant === 'sheet' || activeIndex < 0) return;
    rowRefs.current[activeIndex]?.focus();
    // Focus initial active row on mount for desktop keyboard navigation.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  const isRefreshingAll =
    typeof refreshing === 'boolean' ? refreshing : refreshing.size > 0;

  const isProviderRefreshing = (id: UsageProviderId): boolean =>
    typeof refreshing === 'boolean' ? refreshing : refreshing.has(id);

  const handleKeyDown = (e: KeyboardEvent<HTMLDivElement>) => {
    handlePopoverKeyDown(e, {
      activeIndex,
      rowCount: providers.length,
      onFocusIndex: (idx) => {
        setFocusedIndex(idx);
        rowRefs.current[idx]?.focus();
      },
      onOpenDetails,
      onClose,
    });
  };

  const isChromeLess = variant === 'sheet' || variant === 'embedded';

  return (
    <div
      role="menu"
      aria-label="Usage · all agents"
      onKeyDown={handleKeyDown}
      className={clsx(
        'overflow-hidden',
        isChromeLess
          ? 'w-full'
          : 'w-[420px] max-w-[calc(100vw-1rem)] rounded-xl border border-border bg-surface shadow-2xl',
      )}
    >
      <div className="flex items-center justify-between border-b border-border/60 px-3.5 py-2.5">
        <div className="flex items-baseline gap-1.5 text-[13px]">
          <span className="font-semibold text-fg">Usage</span>
          <span className="text-muted">· all agents</span>
        </div>
        <div className="flex items-center gap-1">
          <button
            type="button"
            aria-label="Refresh all"
            disabled={isRefreshingAll}
            onClick={onRefreshAll}
            className={clsx(
              'inline-flex items-center justify-center rounded-md text-muted transition hover:bg-fg/10 hover:text-fg disabled:opacity-50',
              variant === 'sheet' ? 'min-h-[44px] min-w-[44px]' : 'h-7 w-7',
            )}
          >
            <RefreshCw className={clsx('h-3.5 w-3.5', isRefreshingAll && 'animate-spin')} />
          </button>
          <button
            type="button"
            aria-label="Usage settings"
            onClick={onOpenSettings}
            className={clsx(
              'inline-flex items-center justify-center rounded-md text-muted transition hover:bg-fg/10 hover:text-fg',
              variant === 'sheet' ? 'min-h-[44px] min-w-[44px]' : 'h-7 w-7',
            )}
          >
            <SlidersHorizontal className="h-3.5 w-3.5" />
          </button>
        </div>
      </div>

      <div className="flex flex-col gap-0.5 p-1.5">
        {providers.length === 0 ? (
          <div className="px-2.5 py-4 text-center text-xs text-muted">
            No usage providers visible.
          </div>
        ) : (
          providers.map((provider, idx) => (
            <UsageRow
              key={provider.id}
              provider={provider}
              mode={prefs.mode}
              nowMs={nowMs}
              refreshing={isProviderRefreshing(provider.id)}
              focused={activeIndex === idx}
              variant={variant === 'sheet' ? 'sheet' : 'popover'}
              onFocus={() => setFocusedIndex(idx)}
              onHover={onHoverProvider}
              onRefresh={onRefresh}
              onOpenDetails={onOpenDetails}
              rowRef={(el) => {
                rowRefs.current[idx] = el;
              }}
            />
          ))
        )}
      </div>

      <div className="flex flex-col border-t border-border/60 p-1.5">
        <button
          type="button"
          onClick={onOpenHistory}
          className={clsx(
            'flex w-full items-center justify-between rounded-lg px-2.5 py-2 text-left text-[13px] font-medium text-fg transition hover:bg-fg/[0.06]',
            variant === 'sheet' && 'min-h-[44px]',
          )}
        >
          <span>Usage details &amp; history</span>
          <ChevronRight className="h-3.5 w-3.5 text-muted" aria-hidden />
        </button>
        <button
          type="button"
          disabled
          aria-disabled="true"
          className={clsx(
            'flex w-full cursor-not-allowed items-center justify-between rounded-lg px-2.5 py-2 text-left text-[13px] text-muted opacity-60',
            variant === 'sheet' && 'min-h-[44px]',
          )}
        >
          <span className="flex items-center gap-2">
            <span>Manage accounts</span>
            <span className="rounded bg-fg/10 px-1.5 py-0.5 text-[10px] font-medium text-muted">
              coming soon
            </span>
          </span>
          <ChevronRight className="h-3.5 w-3.5 text-muted" aria-hidden />
        </button>
      </div>
    </div>
  );
}
