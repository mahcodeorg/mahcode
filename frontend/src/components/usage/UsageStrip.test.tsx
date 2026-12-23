import * as React from 'react';
import type { ReactElement } from 'react';
import { renderToStaticMarkup } from 'react-dom/server';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import type { UsageOverview, UsagePrefs } from '../../api/usage';
import { DEFAULT_USAGE_PREFS } from '../../api/usage';
import allOkFixture from '../../test/fixtures/usage/all-ok.json';
import refreshFailedFixture from '../../test/fixtures/usage/refresh-failed.json';
import signInRequiredFixture from '../../test/fixtures/usage/sign-in-required.json';
import { ShellStatusBar, type StatusBarExtras } from '../layout/ShellStatusBar';

const mockUseMediaQuery = vi.fn<() => boolean>(() => true);

vi.mock('../../workspace/useMediaQuery', () => ({
  DESKTOP_QUERY: '(min-width: 900px)',
  useMediaQuery: () => mockUseMediaQuery(),
}));

const { UsageStrip } = await import('./UsageStrip');

const allOk = allOkFixture as UsageOverview;
const failedOverview: UsageOverview = {
  providers: [
    ...(refreshFailedFixture as UsageOverview).providers,
    ...(signInRequiredFixture as UsageOverview).providers,
  ],
};

function findElement(
  node: unknown,
  predicate: (el: ReactElement<Record<string, unknown>>) => boolean,
): ReactElement<Record<string, unknown>> | null {
  if (!node || typeof node !== 'object') return null;
  if (Array.isArray(node)) {
    for (const item of node) {
      const hit = findElement(item, predicate);
      if (hit) return hit;
    }
    return null;
  }
  const el = node as ReactElement<Record<string, unknown>>;
  if (el.props && predicate(el)) return el;
  return el.props?.children ? findElement(el.props.children, predicate) : null;
}

describe('UsageStrip', () => {
  beforeEach(() => {
    mockUseMediaQuery.mockReturnValue(true);
  });

  it('renders Used vs Left label and flips percentages with mode', () => {
    const usedHtml = renderToStaticMarkup(
      <UsageStrip
        overview={allOk}
        prefs={{ ...DEFAULT_USAGE_PREFS, mode: 'used' }}
        onRefreshAll={vi.fn()}
        onRefresh={vi.fn()}
        onModeChange={vi.fn()}
        onOpenSettings={vi.fn()}
      />,
    );
    expect(usedHtml).toContain('>Used<');
    expect(usedHtml).toContain('42%');

    const leftHtml = renderToStaticMarkup(
      <UsageStrip
        overview={allOk}
        prefs={{ ...DEFAULT_USAGE_PREFS, mode: 'left' }}
        onRefreshAll={vi.fn()}
        onRefresh={vi.fn()}
        onModeChange={vi.fn()}
        onOpenSettings={vi.fn()}
      />,
    );
    expect(leftHtml).toContain('>Left<');
    expect(leftHtml).toContain('58%');
  });

  it('renders warning glyph for refresh_failed and sign_in_required providers', () => {
    const html = renderToStaticMarkup(
      <UsageStrip
        overview={failedOverview}
        prefs={DEFAULT_USAGE_PREFS}
        onRefreshAll={vi.fn()}
        onRefresh={vi.fn()}
        onModeChange={vi.fn()}
        onOpenSettings={vi.fn()}
      />,
    );
    expect(html).toContain('⚠');
    expect(html).toContain('Codex Refresh failed');
    expect(html).toContain('Claude Sign-in expired');
  });

  it('calls refreshAll on refresh button click with stopPropagation and opens surface on strip click', () => {
    const onRefreshAll = vi.fn();
    const internals = (
      React as unknown as {
        __CLIENT_INTERNALS_DO_NOT_USE_OR_WARN_USERS_THEY_CANNOT_UPGRADE?: {
          H: Record<string, unknown> | null;
        };
      }
    ).__CLIENT_INTERNALS_DO_NOT_USE_OR_WARN_USERS_THEY_CANNOT_UPGRADE!;
    const prevH = internals.H;
    const states: unknown[] = [];
    const refs: Array<{ current: unknown }> = [];
    const renderWithState = () => {
      let stateIdx = 0;
      let refIdx = 0;
      internals.H = {
        useMemoCache: (n: number) => new Array(n).fill(Symbol.for('react.memo_cache_sentinel')),
        useRef: (init: unknown) => (refs[refIdx++] ??= { current: init }),
        useState: (init: unknown) => {
          const i = stateIdx++;
          if (!(i in states)) states[i] = typeof init === 'function' ? (init as () => unknown)() : init;
          return [
            states[i],
            (next: unknown) => {
              states[i] = typeof next === 'function' ? (next as (p: unknown) => unknown)(states[i]) : next;
            },
          ];
        },
        useEffect: () => {},
      };
      return UsageStrip({
        overview: allOk,
        prefs: DEFAULT_USAGE_PREFS,
        onRefreshAll,
        onRefresh: vi.fn(),
        onModeChange: vi.fn(),
        onOpenSettings: vi.fn(),
      });
    };

    try {
      const tree = renderWithState();

      const surfaceBefore = findElement(
        tree,
        (el) => typeof el.type === 'function' && el.type.name === 'UsageSurface',
      );
      expect(surfaceBefore?.props.open).toBe(false);
      expect(surfaceBefore?.props.anchor).toMatchObject({ side: 'up', align: 'end' });

      const refreshBtn = findElement(
        tree,
        (el) => el.type === 'button' && el.props['aria-label'] === 'Refresh all usage',
      );
      const stopPropagation = vi.fn();
      (refreshBtn?.props.onClick as (e: { stopPropagation: () => void }) => void)({
        stopPropagation,
      });
      expect(stopPropagation).toHaveBeenCalledTimes(1);
      expect(onRefreshAll).toHaveBeenCalledTimes(1);

      const stripBtn = findElement(
        tree,
        (el) => el.props.role === 'button' && el.props['aria-label'] === 'Usage quota',
      );
      (stripBtn?.props.onClick as () => void)();

      const rerendered = renderWithState();
      const surfaceAfter = findElement(
        rerendered,
        (el) => typeof el.type === 'function' && el.type.name === 'UsageSurface',
      );
      expect(surfaceAfter?.props.open).toBe(true);
    } finally {
      internals.H = prevH;
    }
  });

  it('collapses to worstProvider only on narrow screens', () => {
    mockUseMediaQuery.mockReturnValue(false);
    const prefs: UsagePrefs = DEFAULT_USAGE_PREFS;
    const html = renderToStaticMarkup(
      <UsageStrip
        overview={allOk}
        prefs={prefs}
        onRefreshAll={vi.fn()}
        onRefresh={vi.fn()}
        onModeChange={vi.fn()}
        onOpenSettings={vi.fn()}
      />,
    );
    // In all-ok.json, antigravity has the highest headline used_fraction (0.78 -> 78%)
    expect(html).toContain('data-provider-id="antigravity"');
    expect(html).not.toContain('data-provider-id="claude"');
    expect(html).not.toContain('data-provider-id="codex"');
  });
});

describe('ShellStatusBar quota integration', () => {
  const baseExtras = (): StatusBarExtras => ({
    hostCount: { reachable: 1, total: 1 },
    quotas: [
      {
        provider: 'claude',
        label: 'Claude',
        fraction: 0.25,
        percent: '25%',
        tone: 'ok',
        tooltip: 'Claude 25%',
      },
    ],
    processCount: 0,
    relay: null,
    hidden: [],
    onChangeHidden: vi.fn(),
  });

  it('falls back to legacy QuotaMeterChip when usage.overview is null', () => {
    const extras: StatusBarExtras = {
      ...baseExtras(),
      usage: {
        overview: null,
        prefs: DEFAULT_USAGE_PREFS,
        refreshing: new Set(),
        onRefresh: vi.fn(),
        onRefreshAll: vi.fn(),
        onModeChange: vi.fn(),
        onOpenSettings: vi.fn(),
      },
    };
    const html = renderToStaticMarkup(
      <ShellStatusBar
        connection="open"
        serverName="Local"
        version="1.0.0"
        sessions={[]}
        workspace={null}
        extras={extras}
      />,
    );
    expect(html).toContain('Claude quota used');
    expect(html).not.toContain('Usage quota');
  });

  it('renders UsageStrip when usage.overview is present and hides it when quota is in hidden', () => {
    const extras: StatusBarExtras = {
      ...baseExtras(),
      usage: {
        overview: allOk,
        prefs: DEFAULT_USAGE_PREFS,
        refreshing: new Set(),
        onRefresh: vi.fn(),
        onRefreshAll: vi.fn(),
        onModeChange: vi.fn(),
        onOpenSettings: vi.fn(),
      },
    };
    const shownHtml = renderToStaticMarkup(
      <ShellStatusBar
        connection="open"
        serverName="Local"
        version="1.0.0"
        sessions={[]}
        workspace={null}
        extras={extras}
      />,
    );
    expect(shownHtml).toContain('Usage quota');
    expect(shownHtml).not.toContain('Claude quota used');

    const hiddenHtml = renderToStaticMarkup(
      <ShellStatusBar
        connection="open"
        serverName="Local"
        version="1.0.0"
        sessions={[]}
        workspace={null}
        extras={{ ...extras, hidden: ['quota'] }}
      />,
    );
    expect(hiddenHtml).not.toContain('Usage quota');
    expect(hiddenHtml).not.toContain('Claude quota used');
  });
});
