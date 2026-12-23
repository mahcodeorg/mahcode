import type { ReactElement } from 'react';
import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it, vi } from 'vitest';
import type { UsageOverview } from '../../api/usage';
import groupedAntigravityFixture from '../../test/fixtures/usage/grouped-antigravity.json';
import signInRequiredFixture from '../../test/fixtures/usage/sign-in-required.json';
import staleFixture from '../../test/fixtures/usage/stale.json';
import { callComponent } from '../../testutil/callComponent';
import { UsageDetailCard } from './UsageDetailCard';

const grouped = (groupedAntigravityFixture as UsageOverview).providers[0]!;
const signIn = (signInRequiredFixture as UsageOverview).providers[0]!;
const staleProvider = (staleFixture as UsageOverview).providers[0]!;
const NOW_MS = Date.parse('2026-12-23T01:55:00Z'); // 5m after 01:50:00Z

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

describe('UsageDetailCard', () => {
  it('renders all groups and windows of grouped-antigravity with labels and resets-in', () => {
    const html = renderToStaticMarkup(
      <UsageDetailCard
        provider={grouped}
        mode="used"
        nowMs={NOW_MS}
        onRefresh={() => undefined}
        onModeChange={() => undefined}
        onBack={() => undefined}
      />,
    );

    expect(html).toContain('Antigravity');
    expect(html).toContain('Updated 5m ago');
    expect(html).toContain('Claude/GPT');
    expect(html).toContain('Gemini');
    expect(html).toContain('5h');
    expect(html).toContain('Weekly');
    expect(html).toContain('resets in 1h 35m');
    expect(html).toContain('resets in 3d 22h');
    expect(html).toContain('100%');
    expect(html).toContain('65%');
    expect(html).toContain('22%');
    expect(html).toContain('12%');
    expect(html).toContain('title="Show remaining usage"');
    expect(html).toContain('Used');
  });

  it('flips percentages in left mode and calls onModeChange with the other mode', () => {
    const onModeChange = vi.fn();
    const leftHtml = renderToStaticMarkup(
      <UsageDetailCard
        provider={grouped}
        mode="left"
        nowMs={NOW_MS}
        onRefresh={() => undefined}
        onModeChange={onModeChange}
        onBack={() => undefined}
      />,
    );
    expect(leftHtml).toContain('0%');
    expect(leftHtml).toContain('35%');
    expect(leftHtml).toContain('78%');
    expect(leftHtml).toContain('88%');
    expect(leftHtml).toContain('title="Show used usage"');
    expect(leftHtml).toContain('Left');

    const tree = callComponent(UsageDetailCard, {
      provider: grouped,
      mode: 'used',
      nowMs: NOW_MS,
      onRefresh: () => undefined,
      onModeChange,
      onBack: () => undefined,
    });
    const [toggleBtn] = findElements(
      tree,
      (el) => el.type === 'button' && el.props.title === 'Show remaining usage',
    );
    expect(toggleBtn).toBeDefined();
    (toggleBtn!.props.onClick as () => void)();
    expect(onModeChange).toHaveBeenCalledWith('left');
  });

  it('calls onRefresh when refresh button is clicked', () => {
    const onRefresh = vi.fn();
    const tree = callComponent(UsageDetailCard, {
      provider: grouped,
      mode: 'used',
      nowMs: NOW_MS,
      onRefresh,
      onModeChange: () => undefined,
      onBack: () => undefined,
    });
    const [refreshBtn] = findElements(
      tree,
      (el) => el.type === 'button' && el.props['aria-label'] === 'Refresh Antigravity',
    );
    expect(refreshBtn).toBeDefined();
    (refreshBtn!.props.onClick as () => void)();
    expect(onRefresh).toHaveBeenCalledWith('antigravity');
  });

  it('renders status and message for sign-in-required and stale providers', () => {
    const signInHtml = renderToStaticMarkup(
      <UsageDetailCard
        provider={signIn}
        mode="used"
        nowMs={NOW_MS}
        onRefresh={() => undefined}
        onModeChange={() => undefined}
        onBack={() => undefined}
      />,
    );
    expect(signInHtml).toContain('Sign-in expired');
    expect(signInHtml).toContain('Sign-in expired. Re-authenticate to view usage.');
    expect(signInHtml).not.toContain('role="progressbar"');

    const staleHtml = renderToStaticMarkup(
      <UsageDetailCard
        provider={staleProvider}
        mode="used"
        nowMs={NOW_MS}
        onRefresh={() => undefined}
        onModeChange={() => undefined}
        onBack={() => undefined}
      />,
    );
    expect(staleHtml).toContain('Stale');
    expect(staleHtml).toContain('Last refresh timed out; showing cached usage.');
    expect(staleHtml).toContain('role="progressbar"');
  });

  it('renders resetting now when resetIn returns now', () => {
    const pastReset = {
      ...grouped,
      groups: [
        {
          label: 'System default',
          windows: [
            {
              id: '5h',
              label: '5h',
              used_fraction: 0.5,
              resets_at: '2026-12-23T01:00:00Z',
            },
          ],
        },
      ],
    };
    const html = renderToStaticMarkup(
      <UsageDetailCard
        provider={pastReset}
        mode="used"
        nowMs={NOW_MS}
        onRefresh={() => undefined}
        onModeChange={() => undefined}
        onBack={() => undefined}
      />,
    );
    expect(html).toContain('resetting now');
    expect(html).not.toContain('resets in now');
  });
});
