import type { ReactElement } from 'react';
import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it, vi } from 'vitest';
import type { UsageHistory as UsageHistoryData, UsageOverview } from '../../api/usage';
import allOkFixture from '../../test/fixtures/usage/all-ok.json';
import historyFixture from '../../test/fixtures/usage/history.json';
import { callComponent } from '../../testutil/callComponent';
import { handleUsageHistoryKeyDown, UsageHistory } from './UsageHistory';

const allOk = allOkFixture as UsageOverview;
const historyData = historyFixture as UsageHistoryData;
const NOW_MS = Date.parse('2026-12-23T01:50:00Z');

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

const baseProps = () => ({
  overview: allOk,
  history: historyData,
  selection: { provider: 'claude' as const, window: '5h' },
  range: 7 as const,
  mode: 'used' as const,
  nowMs: NOW_MS,
  timeZone: 'UTC',
  onSelect: vi.fn(),
  onRangeChange: vi.fn(),
  onClose: vi.fn(),
});

describe('UsageHistory', () => {
  it('renders providers and windows from all-ok.json inside an accessible dialog', () => {
    const html = renderToStaticMarkup(<UsageHistory {...baseProps()} />);

    expect(html).toContain('role="dialog"');
    expect(html).toContain('aria-modal="true"');
    expect(html).toContain('aria-label="Usage history"');
    expect(html).toContain('Usage details &amp; history');
    expect(html).toContain('Claude');
    expect(html).toContain('Codex');
    expect(html).toContain('Antigravity');
    expect(html).toContain('OpenCode Go');
    expect(html).toContain('Claude/GPT');
    expect(html).toContain('Gemini');
    expect(html).toContain('Weekly');
    expect(html).toContain('Monthly');
    expect(html).toContain('42%');
    expect(html).toContain('85%');
  });

  it('renders SVG chart, summary, gridlines, and threshold lines with history.json at fixed nowMs', () => {
    const html30 = renderToStaticMarkup(<UsageHistory {...baseProps()} range={30} />);
    expect(html30).toContain('role="img"');
    expect(html30).toContain('aria-label="Usage history for Claude 5h: latest 42%, peak 58%"');
    expect(html30).toContain('0%');
    expect(html30).toContain('50%');
    expect(html30).toContain('100%');
    expect(html30).toContain('Latest');
    expect(html30).toContain('Peak');
    expect(html30).toContain('Average');
    expect(html30).toContain('37%'); // (12+34+58+42)/4 = 36.5% -> 37%
    expect(html30).toContain('text-warn');
    expect(html30).toContain('text-danger');
    expect(html30).toContain('<circle');

    const leftHtml = renderToStaticMarkup(<UsageHistory {...baseProps()} range={30} mode="left" />);
    expect(leftHtml).toContain('Min left');
    expect(leftHtml).not.toContain('>Peak<');
  });

  it('calls onRangeChange, onSelect, and onClose on user interactions and Escape', () => {
    const props = baseProps();
    const tree = callComponent(UsageHistory, props);

    const thirtyBtn = findElements(
      tree,
      (el) => el.type === 'button' && el.props['data-range'] === 30,
    )[0]!;
    (thirtyBtn.props.onClick as () => void)();
    expect(props.onRangeChange).toHaveBeenCalledWith(30);

    const closeEl = findElements(
      tree,
      (el) => typeof el.type === 'function' && el.type.name === 'UsageHistoryCloseButton',
    )[0]!;
    (closeEl.props.onClose as () => void)();
    expect(props.onClose).toHaveBeenCalledTimes(1);

    // Invoke ProviderWindowList to test window selection callback
    const listEl = findElements(tree, (el) => typeof el.type === 'function' && el.type.name === 'ProviderWindowList')[0]!;
    const listTree = callComponent(listEl.type as (p: Record<string, unknown>) => unknown, listEl.props);
    const codexWeeklyBtn = findElements(
      listTree,
      (el) =>
        el.type === 'button' &&
        el.props['data-provider-id'] === 'codex' &&
        el.props['data-window-id'] === 'weekly',
    )[0]!;
    (codexWeeklyBtn.props.onClick as () => void)();
    expect(props.onSelect).toHaveBeenCalledWith({ provider: 'codex', window: 'weekly' });

    // Escape key closes dialog
    const preventDefault = vi.fn();
    handleUsageHistoryKeyDown({ key: 'Escape', preventDefault }, props.onClose);
    expect(preventDefault).toHaveBeenCalledTimes(1);
    expect(props.onClose).toHaveBeenCalledTimes(2);
  });

  it('renders empty, loading, and error states', () => {
    const emptyHtml = renderToStaticMarkup(
      <UsageHistory {...baseProps()} history={{ points: [] }} />,
    );
    expect(emptyHtml).toContain('No samples yet for this window');
    expect(emptyHtml).not.toContain('<svg role="img"');

    const loadingHtml = renderToStaticMarkup(
      <UsageHistory {...baseProps()} loading history={null} />,
    );
    expect(loadingHtml).toContain('aria-busy="true"');
    expect(loadingHtml).toContain('animate-pulse');

    const errorHtml = renderToStaticMarkup(
      <UsageHistory {...baseProps()} error="Failed to load usage history" />,
    );
    expect(errorHtml).toContain('role="alert"');
    expect(errorHtml).toContain('Failed to load usage history');
  });
});
