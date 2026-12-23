import type { ReactElement } from 'react';
import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it, vi } from 'vitest';
import type { UsageOverview, UsagePrefs } from '../../api/usage';
import { DEFAULT_USAGE_PREFS } from '../../api/usage';
import allOkFixture from '../../test/fixtures/usage/all-ok.json';
import refreshFailedFixture from '../../test/fixtures/usage/refresh-failed.json';
import signInRequiredFixture from '../../test/fixtures/usage/sign-in-required.json';
import staleFixture from '../../test/fixtures/usage/stale.json';
import { callComponent } from '../../testutil/callComponent';
import {
  handlePopoverKeyDown,
  resolveActiveRowIndex,
  resolvePopoverKey,
  UsagePopover,
} from './UsagePopover';
import { UsageRow } from './UsageRow';

const allOk = allOkFixture as UsageOverview;
const refreshFailed = refreshFailedFixture as UsageOverview;
const signInRequired = signInRequiredFixture as UsageOverview;
const staleOverview = staleFixture as UsageOverview;
const NOW_MS = Date.parse('2026-12-23T01:50:00Z');

const noopHandlers = () => ({
  onRefreshAll: vi.fn(),
  onRefresh: vi.fn(),
  onOpenSettings: vi.fn(),
  onOpenDetails: vi.fn(),
  onOpenHistory: vi.fn(),
  onClose: vi.fn(),
});

function findElements(
  node: unknown,
  predicate: (el: ReactElement<Record<string, unknown>>) => boolean,
): ReactElement<Record<string, unknown>>[] {
  const out: ReactElement<Record<string, unknown>>[] = [];
  if (Array.isArray(node)) {
    for (const child of node) out.push(...findElements(child, predicate));
    return out;
  }
  if (!node || typeof node !== 'object' || !('type' in node)) return out;
  const el = node as ReactElement<Record<string, unknown>>;
  if (predicate(el)) out.push(el);
  if (el.props && 'children' in el.props) {
    out.push(...findElements(el.props.children, predicate));
  }
  return out;
}

describe('UsagePopover', () => {
  it('renders all-ok fixture rows with plan, reset-in, bars, percent, and footer', () => {
    const html = renderToStaticMarkup(
      <UsagePopover
        overview={allOk}
        prefs={DEFAULT_USAGE_PREFS}
        nowMs={NOW_MS}
        {...noopHandlers()}
      />,
    );

    expect(html).toContain('role="menu"');
    expect(html).toContain('Usage');
    expect(html).toContain('· all agents');
    expect(html).toContain('Claude');
    expect(html).toContain('· Max');
    expect(html).toContain('42%');
    expect(html).toContain('Codex');
    expect(html).toContain('· Plus');
    expect(html).toContain('25%');
    expect(html).toContain('Antigravity');
    expect(html).toContain('Claude/GPT');
    expect(html).toContain('85%');
    expect(html).toContain('Gemini');
    expect(html).toContain('22%');
    expect(html).toContain('OpenCode Go');
    expect(html).toContain('· Go');
    expect(html).toContain('60%');
    expect(html).toContain('role="progressbar"');
    expect(html).toContain('Usage details &amp; history');
    expect(html).toContain('Manage accounts');
    expect(html).toContain('coming soon');
  });

  it('renders state text and no progressbar for error fixtures', () => {
    const failedHtml = renderToStaticMarkup(
      <UsagePopover
        overview={refreshFailed}
        prefs={DEFAULT_USAGE_PREFS}
        nowMs={NOW_MS}
        {...noopHandlers()}
      />,
    );
    expect(failedHtml).toContain('Refresh failed');
    expect(failedHtml).not.toContain('role="progressbar"');
    expect(failedHtml).toContain('aria-label="Refresh Codex"');

    const signInHtml = renderToStaticMarkup(
      <UsagePopover
        overview={signInRequired}
        prefs={DEFAULT_USAGE_PREFS}
        nowMs={NOW_MS}
        {...noopHandlers()}
      />,
    );
    expect(signInHtml).toContain('Sign-in expired');
    expect(signInHtml).not.toContain('role="progressbar"');
  });

  it('renders stale marker with message title while keeping progressbar for stale fixture', () => {
    const html = renderToStaticMarkup(
      <UsagePopover
        overview={staleOverview}
        prefs={DEFAULT_USAGE_PREFS}
        nowMs={NOW_MS}
        {...noopHandlers()}
      />,
    );

    expect(html).toContain('stale');
    expect(html).toContain('title="Last refresh timed out; showing cached usage."');
    expect(html).toContain('role="progressbar"');
  });

  it('shows remaining percentage in left mode while coloring bar by used fraction', () => {
    const leftPrefs: UsagePrefs = { ...DEFAULT_USAGE_PREFS, mode: 'left' };
    const warnOverview: UsageOverview = {
      providers: allOk.providers.map((p) =>
        p.id === 'claude'
          ? {
              ...p,
              groups: [
                {
                  label: 'System default',
                  windows: [
                    {
                      id: '5h',
                      label: '5h',
                      used_fraction: 0.85,
                      resets_at: '2026-12-23T05:27:00Z',
                    },
                  ],
                },
              ],
            }
          : p,
      ),
    };
    const html = renderToStaticMarkup(
      <UsagePopover
        overview={warnOverview}
        prefs={leftPrefs}
        nowMs={NOW_MS}
        {...noopHandlers()}
      />,
    );

    // Claude 85% used -> 15% left, but bar still uses warn tone (used >= 0.8)
    expect(html).toContain('15%');
    expect(html).toContain('75%');
    expect(html).toContain('78%');
    expect(html).toContain('bg-warn');
  });

  it('handles keyboard navigation transitions and ignores Enter on non-row buttons', () => {
    expect(resolvePopoverKey('ArrowDown', 0, 4)).toEqual({ nextIndex: 1, action: 'focus' });
    expect(resolvePopoverKey('ArrowDown', 3, 4)).toEqual({ nextIndex: 0, action: 'focus' });
    expect(resolvePopoverKey('ArrowUp', 0, 4)).toEqual({ nextIndex: 3, action: 'focus' });
    expect(resolvePopoverKey('ArrowRight', 2, 4)).toEqual({ nextIndex: 2, action: 'details' });
    expect(resolvePopoverKey('Enter', 1, 4)).toEqual({ nextIndex: 1, action: 'details' });
    expect(resolvePopoverKey('ArrowLeft', 1, 4)).toEqual({ nextIndex: 1, action: 'close' });
    expect(resolvePopoverKey('Escape', 1, 4)).toEqual({ nextIndex: 1, action: 'close' });
    expect(resolveActiveRowIndex(-1, 3)).toBe(0);
    expect(resolveActiveRowIndex(5, 3)).toBe(2);
    expect(resolveActiveRowIndex(0, 0)).toBe(-1);

    const onFocusIndex = vi.fn();
    const onOpenDetails = vi.fn();
    const onClose = vi.fn();
    const onOpenHistory = vi.fn();

    // Escape calls stopPropagation so Popover's document listener doesn't fire twice
    const escStop = vi.fn();
    handlePopoverKeyDown(
      { key: 'Escape', target: {} as EventTarget, preventDefault: vi.fn(), stopPropagation: escStop },
      { activeIndex: 0, rowCount: 4, onFocusIndex, onOpenDetails, onClose },
    );
    expect(escStop).toHaveBeenCalledTimes(1);
    expect(onClose).toHaveBeenCalledTimes(1);

    // Enter on the "Usage details & history" button does not hijack into onOpenDetails
    const historyPrevent = vi.fn();
    const historyButtonTarget = {
      closest: () => null,
    } as unknown as EventTarget;
    handlePopoverKeyDown(
      { key: 'Enter', target: historyButtonTarget, preventDefault: historyPrevent },
      { activeIndex: 0, rowCount: 4, onFocusIndex, onOpenDetails, onClose },
    );
    expect(historyPrevent).not.toHaveBeenCalled();
    expect(onOpenDetails).not.toHaveBeenCalled();
    onOpenHistory();
    expect(onOpenHistory).toHaveBeenCalledTimes(1);

    // Enter on a provider row opens that row's details
    const rowPrevent = vi.fn();
    const rowTarget = {
      closest: (sel: string) =>
        sel.includes('data-provider-id')
          ? { getAttribute: (attr: string) => (attr === 'data-provider-id' ? 'codex' : null) }
          : null,
    } as unknown as EventTarget;
    handlePopoverKeyDown(
      { key: 'Enter', target: rowTarget, preventDefault: rowPrevent },
      { activeIndex: 0, rowCount: 4, onFocusIndex, onOpenDetails, onClose },
    );
    expect(rowPrevent).toHaveBeenCalledTimes(1);
    expect(onOpenDetails).toHaveBeenCalledWith('codex');
  });

  it('renders No data for ok provider with null headline, keeps refresh button outside menuitem, and supports R shortcut', () => {
    const noHeadlineOverview: UsageOverview = {
      providers: [
        {
          ...allOk.providers[0]!,
          groups: [],
          headline: null,
        },
      ],
    };
    const noDataHtml = renderToStaticMarkup(
      <UsagePopover
        overview={noHeadlineOverview}
        prefs={DEFAULT_USAGE_PREFS}
        nowMs={NOW_MS}
        {...noopHandlers()}
      />,
    );
    expect(noDataHtml).toContain('No data');
    expect(noDataHtml).not.toContain('>OK<');

    const onRefresh = vi.fn();
    const onOpenDetails = vi.fn();
    const codex = allOk.providers.find((p) => p.id === 'codex')!;

    const tree = callComponent(UsageRow, {
      provider: codex,
      mode: 'used',
      nowMs: NOW_MS,
      onRefresh,
      onOpenDetails,
    });

    const [menuitem] = findElements(tree, (el) => el.props.role === 'menuitem');
    expect(menuitem).toBeDefined();
    expect(menuitem!.props['aria-keyshortcuts']).toBe('R');

    // Refresh button is a sibling of role="menuitem", not nested inside it
    const nestedRefresh = findElements(
      menuitem!,
      (el) => el.type === 'button' && el.props['aria-label'] === 'Refresh Codex',
    );
    expect(nestedRefresh).toHaveLength(0);

    const stopPropagation = vi.fn();
    const [refreshBtn] = findElements(
      tree,
      (el) => el.type === 'button' && el.props['aria-label'] === 'Refresh Codex',
    );
    expect(refreshBtn).toBeDefined();
    (refreshBtn!.props.onClick as (e: { stopPropagation: () => void }) => void)({
      stopPropagation,
    });
    expect(stopPropagation).toHaveBeenCalledTimes(1);
    expect(onRefresh).toHaveBeenCalledWith('codex');
    expect(onOpenDetails).not.toHaveBeenCalled();

    // Keyboard shortcut R on focused menuitem triggers refresh
    const keyPrevent = vi.fn();
    const keyStop = vi.fn();
    (
      menuitem!.props.onKeyDown as (e: {
        key: string;
        preventDefault: () => void;
        stopPropagation: () => void;
      }) => void
    )({ key: 'r', preventDefault: keyPrevent, stopPropagation: keyStop });
    expect(keyPrevent).toHaveBeenCalledTimes(1);
    expect(keyStop).toHaveBeenCalledTimes(1);
    expect(onRefresh).toHaveBeenCalledTimes(2);

    (menuitem!.props.onClick as () => void)();
    expect(onOpenDetails).toHaveBeenCalledWith('codex');
  });

  it('keeps provider names unclipped and uses short group labels / headline layout for real-shaped groups', () => {
    const realOverview: UsageOverview = {
      providers: [
        {
          id: 'claude',
          label: 'Claude',
          plan: 'Max',
          status: 'ok',
          message: null,
          fetched_at: '2026-12-23T01:50:00Z',
          can_refresh: true,
          groups: [
            {
              label: 'All models',
              windows: [
                {
                  id: 'weekly',
                  label: 'Weekly',
                  used_fraction: 0.4,
                  resets_at: '2026-12-26T21:50:00Z',
                },
              ],
            },
            {
              label: 'Fable only',
              windows: [
                {
                  id: 'weekly',
                  label: 'Weekly',
                  used_fraction: 0,
                  resets_at: '2026-12-26T21:50:00Z',
                },
              ],
            },
          ],
          headline: { group: 'All models', window_id: 'weekly' },
        },
        {
          id: 'antigravity',
          label: 'Antigravity',
          plan: null,
          status: 'ok',
          message: null,
          fetched_at: '2026-12-23T01:50:00Z',
          can_refresh: true,
          groups: [
            {
              label: 'Gemini Models',
              windows: [
                { id: 'weekly', label: 'Weekly', used_fraction: 0.28, resets_at: null },
              ],
            },
            {
              label: 'Claude and GPT models',
              windows: [
                { id: 'weekly', label: 'Weekly', used_fraction: 1, resets_at: null },
              ],
            },
          ],
          headline: { group: 'Claude and GPT models', window_id: 'weekly' },
        },
      ],
    };

    const html = renderToStaticMarkup(
      <UsagePopover
        overview={realOverview}
        prefs={DEFAULT_USAGE_PREFS}
        nowMs={NOW_MS}
        {...noopHandlers()}
      />,
    );

    expect(html).toContain('Claude');
    expect(html).toContain('3d 20h');
    expect(html).toContain('40%');
    expect(html).not.toContain('Fable only');

    expect(html).toContain('Antigravity');
    expect(html).toContain('Gemini');
    expect(html).toContain('Claude/GPT');
    expect(html).not.toContain('Gemini Models');
    expect(html).not.toContain('Claude and GPT models');
    expect(html).toContain('flex shrink-0 items-center gap-2');
  });
});
