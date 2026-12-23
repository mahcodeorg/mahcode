import type { ReactNode } from 'react';
import { renderToStaticMarkup } from 'react-dom/server';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import type { UsageOverview } from '../../api/usage';
import { DEFAULT_USAGE_PREFS } from '../../api/usage';
import allOkFixture from '../../test/fixtures/usage/all-ok.json';
import { callComponent } from '../../testutil/callComponent';
import { handleDetailCardKeyDown } from './UsageDetailCard';
import { handlePopoverKeyDown } from './UsagePopover';
import { UsageRow } from './UsageRow';
import { placeDetailFlyout, UsageSurface } from './UsageSurface';

const mockUseMediaQuery = vi.fn<() => boolean>(() => true);

vi.mock('../../workspace/useMediaQuery', () => ({
  DESKTOP_QUERY: '(min-width: 900px)',
  useMediaQuery: () => mockUseMediaQuery(),
}));

let lastPopoverProps:
  | { label: string; sheetOnMobile?: boolean; onClose: () => void }
  | undefined;

vi.mock('../ui/Popover', () => ({
  Popover: ({
    children,
    label,
    sheetOnMobile,
    onClose,
  }: {
    children: ReactNode;
    label: string;
    sheetOnMobile?: boolean;
    onClose: () => void;
  }) => {
    lastPopoverProps = { label, sheetOnMobile, onClose };
    return (
      <div
        data-testid="usage-popover-shell"
        data-sheet-on-mobile={String(Boolean(sheetOnMobile))}
        aria-label={label}
      >
        {children}
      </div>
    );
  },
}));

const allOk = allOkFixture as UsageOverview;
const NOW_MS = Date.parse('2026-12-23T01:50:00Z');

const baseProps = () => ({
  open: true,
  overview: allOk,
  prefs: DEFAULT_USAGE_PREFS,
  nowMs: NOW_MS,
  onRefreshAll: vi.fn(),
  onRefresh: vi.fn(),
  onOpenSettings: vi.fn(),
  onOpenDetails: vi.fn(),
  onOpenHistory: vi.fn(),
  onModeChange: vi.fn(),
  onOpenChange: vi.fn(),
});

describe('UsageSurface', () => {
  beforeEach(() => {
    mockUseMediaQuery.mockReturnValue(true);
    lastPopoverProps = undefined;
  });

  it('returns null when open is false', () => {
    const html = renderToStaticMarkup(<UsageSurface {...baseProps()} open={false} />);
    expect(html).toBe('');
  });

  it('renders embedded UsagePopover inside Popover on desktop without double chrome', () => {
    mockUseMediaQuery.mockReturnValue(true);
    const props = baseProps();
    const html = renderToStaticMarkup(<UsageSurface {...props} />);
    expect(html).toContain('data-testid="usage-popover-shell"');
    expect(html).toContain('data-sheet-on-mobile="true"');
    expect(html).toContain('<div role="menu" aria-label="Usage · all agents" class="overflow-hidden w-full">');
    expect(html).not.toContain('data-popover-inside');

    lastPopoverProps?.onClose();
    expect(props.onOpenChange).toHaveBeenCalledWith(false);
  });

  it('renders desktop detail card outside the popover shell with data-popover-inside', () => {
    mockUseMediaQuery.mockReturnValue(true);
    const props = baseProps();
    const html = renderToStaticMarkup(
      <UsageSurface {...props} initialSelectedId="codex" />,
    );

    const shellEndIdx = html.indexOf('<div data-popover-inside="true"');
    expect(shellEndIdx).toBeGreaterThan(-1);
    const insideShell = html.slice(0, shellEndIdx);
    const outsideShell = html.slice(shellEndIdx);

    expect(insideShell).toContain('data-testid="usage-popover-shell"');
    expect(insideShell).not.toContain('aria-label="Codex usage details"');
    expect(outsideShell).toContain('aria-label="Codex usage details"');
    expect(outsideShell).toContain('w-[300px]');

    // Closing Popover (e.g. outside click) closes everything even when flyout is open
    lastPopoverProps?.onClose();
    expect(props.onOpenChange).toHaveBeenCalledWith(false);
  });

  it('placeDetailFlyout places right when space allows, flips left near right edge, and clamps to measured height', () => {
    expect(
      placeDetailFlyout({ left: 100, right: 480, top: 80 }, { width: 1200, height: 800 }, 320),
    ).toEqual({ left: 488, top: 80, maxHeight: 784 });

    expect(
      placeDetailFlyout({ left: 800, right: 1180, top: 80 }, { width: 1200, height: 800 }, 320),
    ).toEqual({ left: 492, top: 80, maxHeight: 784 });

    expect(
      placeDetailFlyout({ left: 100, right: 480, top: 700 }, { width: 1200, height: 800 }, 400),
    ).toEqual({ left: 488, top: 392, maxHeight: 784 });
  });

  it('renders UsageSheetContent inside Popover on mobile and switches between list and full-width detail card', () => {
    mockUseMediaQuery.mockReturnValue(false);
    const props = baseProps();

    const listHtml = renderToStaticMarkup(<UsageSurface {...props} />);
    expect(listHtml).toContain('data-testid="usage-popover-shell"');
    expect(listHtml).toContain('data-sheet-on-mobile="true"');
    expect(listHtml).toContain('min-h-[44px]');
    expect(listHtml).toContain('role="menu"');
    expect(listHtml).not.toContain('aria-label="Back to providers"');

    const detailHtml = renderToStaticMarkup(
      <UsageSurface {...props} initialSelectedId="codex" />,
    );
    expect(detailHtml).toContain('aria-label="Back to providers"');
    expect(detailHtml).toContain('All providers');
    expect(detailHtml).toContain('aria-label="Codex usage details"');
    expect(detailHtml).not.toContain('role="menu"');
    expect(detailHtml).not.toContain('w-[300px]');

    lastPopoverProps?.onClose();
    expect(props.onOpenChange).toHaveBeenCalledWith(false);
  });

  it('opens detail card on ArrowRight and hover, and closes card on Escape/ArrowLeft without closing popover', () => {
    const onOpenDetails = vi.fn();
    const onClose = vi.fn();
    const rowTarget = {
      closest: (sel: string) =>
        sel.includes('data-provider-id')
          ? { getAttribute: (attr: string) => (attr === 'data-provider-id' ? 'antigravity' : null) }
          : null,
    } as unknown as EventTarget;

    handlePopoverKeyDown(
      { key: 'ArrowRight', target: rowTarget, preventDefault: vi.fn() },
      {
        activeIndex: 2,
        rowCount: 4,
        onFocusIndex: vi.fn(),
        onOpenDetails,
        onClose,
      },
    );
    expect(onOpenDetails).toHaveBeenCalledWith('antigravity');
    expect(onClose).not.toHaveBeenCalled();

    const onBack = vi.fn();
    const preventDefault = vi.fn();
    const stopPropagation = vi.fn();
    handleDetailCardKeyDown({ key: 'Escape', preventDefault, stopPropagation }, onBack);
    expect(preventDefault).toHaveBeenCalledTimes(1);
    expect(stopPropagation).toHaveBeenCalledTimes(1);
    expect(onBack).toHaveBeenCalledTimes(1);

    handleDetailCardKeyDown({ key: 'ArrowLeft', preventDefault, stopPropagation }, onBack);
    expect(onBack).toHaveBeenCalledTimes(2);

    const onHover = vi.fn();
    const codex = allOk.providers.find((p) => p.id === 'codex')!;
    const tree = callComponent(UsageRow, {
      provider: codex,
      mode: 'used',
      nowMs: NOW_MS,
      onHover,
      onRefresh: vi.fn(),
      onOpenDetails: vi.fn(),
    });
    const menuitem = tree.props.children[0];
    (menuitem.props.onMouseEnter as () => void)();
    expect(onHover).toHaveBeenCalledWith('codex');
  });
});
