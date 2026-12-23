import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it, vi } from 'vitest';
import type { UsageOverview } from '../../api/usage';
import { DEFAULT_USAGE_PREFS } from '../../api/usage';
import allOkFixture from '../../test/fixtures/usage/all-ok.json';
import { callComponent } from '../../testutil/callComponent';
import { handleDetailCardKeyDown } from './UsageDetailCard';
import { UsagePanel } from './UsagePanel';
import { handlePopoverKeyDown } from './UsagePopover';
import { UsageRow } from './UsageRow';

const allOk = allOkFixture as UsageOverview;
const NOW_MS = Date.parse('2026-12-23T01:50:00Z');

const baseProps = () => ({
  overview: allOk,
  prefs: DEFAULT_USAGE_PREFS,
  nowMs: NOW_MS,
  onRefreshAll: vi.fn(),
  onRefresh: vi.fn(),
  onOpenSettings: vi.fn(),
  onOpenDetails: vi.fn(),
  onOpenHistory: vi.fn(),
  onClose: vi.fn(),
  onModeChange: vi.fn(),
});

describe('UsagePanel', () => {
  it('renders only the popover when no provider is selected, and renders the detail card when selected', () => {
    const closedHtml = renderToStaticMarkup(<UsagePanel {...baseProps()} />);
    expect(closedHtml).toContain('role="menu"');
    expect(closedHtml).not.toContain('role="region"');

    const openHtml = renderToStaticMarkup(
      <UsagePanel {...baseProps()} initialSelectedId="codex" />,
    );
    expect(openHtml).toContain('role="menu"');
    expect(openHtml).toContain('role="region"');
    expect(openHtml).toContain('aria-label="Codex usage details"');
    expect(openHtml).toContain('System default');
  });

  it('opens card for the targeted provider on ArrowRight', () => {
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
  });

  it('closes the detail card on Escape and ArrowLeft without closing the popover', () => {
    const onBack = vi.fn();
    const preventDefault = vi.fn();
    const stopPropagation = vi.fn();

    handleDetailCardKeyDown({ key: 'Escape', preventDefault, stopPropagation }, onBack);
    expect(preventDefault).toHaveBeenCalledTimes(1);
    expect(stopPropagation).toHaveBeenCalledTimes(1);
    expect(onBack).toHaveBeenCalledTimes(1);

    handleDetailCardKeyDown({ key: 'ArrowLeft', preventDefault, stopPropagation }, onBack);
    expect(onBack).toHaveBeenCalledTimes(2);
  });

  it('triggers hover callback on row mouseenter to open the detail card', () => {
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
    (tree.props.onMouseEnter as () => void)();
    expect(onHover).toHaveBeenCalledWith('codex');
  });
});
