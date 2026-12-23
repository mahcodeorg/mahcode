import { useEffect, useRef, useState } from 'react';
import { clsx } from 'clsx';
import { RefreshCw } from 'lucide-react';
import { ApiError } from '../../api/errors';
import type {
  UsageHistory as UsageHistoryData,
  UsageHistoryQuery,
  UsageMode,
  UsageOverview,
  UsagePrefs,
  UsageProviderId,
} from '../../api/usage';
import { DESKTOP_QUERY, useMediaQuery } from '../../workspace/useMediaQuery';
import type { QuotaMeterTone } from '../shell/quotaMeter';
import { UsageHistory, type UsageHistorySelection } from './UsageHistory';
import { UsageProviderMark } from './UsageRow';
import { UsageSurface } from './UsageSurface';
import {
  displayFraction,
  formatPercent,
  headlineWindow,
  orderedProviders,
  rowTone,
  statusText,
  worstProvider,
} from './usageModel';

const DAY_MS = 24 * 60 * 60 * 1000;

const TONE_TEXT: Record<QuotaMeterTone, string> = {
  ok: 'text-fg',
  warn: 'text-warn',
  danger: 'text-danger',
};

export interface UsageStripProps {
  overview: UsageOverview;
  prefs: UsagePrefs;
  refreshing?: Set<UsageProviderId>;
  onRefreshAll: () => void;
  onRefresh: (id: UsageProviderId) => void;
  onModeChange: (mode: UsageMode) => void;
  onOpenSettings: () => void;
  getHistory?: (query: UsageHistoryQuery) => Promise<UsageHistoryData>;
}

function defaultHistorySelection(
  overview: UsageOverview,
  prefs: UsagePrefs,
): UsageHistorySelection {
  const ordered = orderedProviders(overview, prefs);
  const candidates = ordered.length > 0 ? ordered : overview.providers;
  for (const provider of candidates) {
    const hw = headlineWindow(provider);
    if (hw) return { provider: provider.id, window: hw.id };
    for (const group of provider.groups) {
      if (group.windows[0]) {
        return { provider: provider.id, window: group.windows[0].id };
      }
    }
  }
  return { provider: candidates[0]?.id ?? 'claude', window: '5h' };
}

export function UsageStrip({
  overview,
  prefs,
  refreshing,
  onRefreshAll,
  onRefresh,
  onModeChange,
  onOpenSettings,
  getHistory,
}: UsageStripProps) {
  const desktop = useMediaQuery(DESKTOP_QUERY);
  const stripRef = useRef<HTMLDivElement>(null);
  const [open, setOpen] = useState(false);

  const [historyOpen, setHistoryOpen] = useState(false);
  const [historySelection, setHistorySelection] = useState<UsageHistorySelection | null>(null);
  const [historyRange, setHistoryRange] = useState<7 | 30>(7);
  const [historyData, setHistoryData] = useState<UsageHistoryData | null>(null);
  const [historyLoading, setHistoryLoading] = useState(false);
  const [historyError, setHistoryError] = useState<string | null>(null);

  const visible = orderedProviders(overview, prefs);
  const shownProviders = desktop
    ? visible
    : (() => {
        const worst = worstProvider(overview, prefs);
        return worst ? [worst] : [];
      })();

  const isRefreshingAll = Boolean(refreshing && refreshing.size > 0);
  const activeSelection = historySelection ?? defaultHistorySelection(overview, prefs);

  useEffect(() => {
    if (!historyOpen) return;
    if (!getHistory) {
      setHistoryData({ points: [] });
      setHistoryLoading(false);
      setHistoryError(null);
      return;
    }
    let cancelled = false;
    setHistoryLoading(true);
    setHistoryError(null);
    const since = new Date(Date.now() - historyRange * DAY_MS).toISOString();
    getHistory({
      provider: activeSelection.provider,
      window: activeSelection.window,
      since,
    })
      .then((data) => {
        if (cancelled) return;
        setHistoryData(data);
        setHistoryError(null);
      })
      .catch((err) => {
        if (cancelled) return;
        if (err instanceof ApiError && err.status === 404) {
          setHistoryData({ points: [] });
          setHistoryError(null);
        } else {
          setHistoryData(null);
          setHistoryError(err instanceof Error ? err.message : String(err));
        }
      })
      .finally(() => {
        if (!cancelled) setHistoryLoading(false);
      });
    return () => {
      cancelled = true;
    };
  }, [historyOpen, activeSelection.provider, activeSelection.window, historyRange, getHistory]);

  return (
    <>
      <div
        ref={stripRef}
        role="button"
        tabIndex={0}
        aria-label="Usage quota"
        aria-expanded={open}
        aria-haspopup="dialog"
        onClick={() => setOpen((prev) => !prev)}
        onKeyDown={(e) => {
          if (e.key === 'Enter' || e.key === ' ') {
            e.preventDefault();
            setOpen((prev) => !prev);
          }
        }}
        className="inline-flex cursor-pointer items-center gap-1.5 rounded px-1 py-0.5 transition-colors hover:bg-fg/10 focus-visible:outline-none focus-visible:ring-1 focus-visible:ring-accent"
      >
        <span className="text-muted">{prefs.mode === 'left' ? 'Left' : 'Used'}</span>
        {shownProviders.map((provider) => {
          const failed =
            provider.status === 'refresh_failed' || provider.status === 'sign_in_required';
          const hw = headlineWindow(provider);
          return (
            <span
              key={provider.id}
              data-provider-id={provider.id}
              className="inline-flex items-center gap-1"
            >
              <UsageProviderMark id={provider.id} />
              {failed ? (
                <span
                  aria-label={`${provider.label} ${statusText(provider.status)}`}
                  title={provider.message ?? statusText(provider.status)}
                  className="text-warn"
                >
                  ⚠
                </span>
              ) : hw ? (
                <span
                  className={clsx(
                    'font-mono tabular-nums',
                    TONE_TEXT[rowTone(hw.used_fraction)],
                  )}
                >
                  {formatPercent(displayFraction(hw.used_fraction, prefs.mode))}
                </span>
              ) : (
                <span className="font-mono text-muted">—</span>
              )}
            </span>
          );
        })}
        <button
          type="button"
          aria-label="Refresh all usage"
          title="Refresh all usage"
          disabled={isRefreshingAll}
          onClick={(e) => {
            e.stopPropagation();
            onRefreshAll();
          }}
          onKeyDown={(e) => {
            if (e.key === 'Enter' || e.key === ' ') {
              e.stopPropagation();
            }
          }}
          className="inline-flex h-4 w-4 items-center justify-center rounded text-muted transition hover:bg-fg/10 hover:text-fg disabled:opacity-50"
        >
          <RefreshCw
            className={clsx('h-3 w-3', isRefreshingAll && 'animate-spin')}
            aria-hidden
          />
        </button>
      </div>

      <UsageSurface
        open={open}
        onOpenChange={setOpen}
        anchor={{ ref: stripRef, side: 'up', align: 'end' }}
        overview={overview}
        prefs={prefs}
        refreshing={refreshing}
        onRefreshAll={onRefreshAll}
        onRefresh={onRefresh}
        onModeChange={onModeChange}
        onOpenSettings={() => {
          setOpen(false);
          onOpenSettings();
        }}
        onOpenDetails={() => {}}
        onOpenHistory={() => {
          setOpen(false);
          setHistorySelection(defaultHistorySelection(overview, prefs));
          setHistoryOpen(true);
        }}
      />

      {historyOpen && (
        <UsageHistory
          overview={overview}
          history={historyData}
          loading={historyLoading}
          error={historyError}
          selection={activeSelection}
          range={historyRange}
          mode={prefs.mode}
          onSelect={setHistorySelection}
          onRangeChange={setHistoryRange}
          onClose={() => setHistoryOpen(false)}
        />
      )}
    </>
  );
}
