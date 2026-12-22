import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it, vi } from 'vitest';
import type { AntigravityQuotaSnapshot } from '../../../api/types';
import { formatCacheAge, isResetPassed } from '../../../session/quotaModel';
import { QuotaSection } from './QuotaSection';

describe('quotaModel helpers', () => {
  const now = Date.parse('2026-12-22T15:00:00Z');

  it('formats cache age compactly', () => {
    expect(formatCacheAge('2026-12-22T14:59:30Z', now)).toBe('<1m ago');
    expect(formatCacheAge('2026-12-22T14:48:00Z', now)).toBe('12m ago');
    expect(formatCacheAge('2026-12-22T12:00:00Z', now)).toBe('3h ago');
    expect(formatCacheAge('2026-12-20T15:00:00Z', now)).toBe('2d ago');
    expect(formatCacheAge(null, now)).toBeNull();
  });

  it('detects past reset timestamps', () => {
    expect(isResetPassed('2026-12-22T14:59:59Z', now)).toBe(true);
    expect(isResetPassed('2026-12-22T15:00:00Z', now)).toBe(true);
    expect(isResetPassed('2026-12-22T15:00:01Z', now)).toBe(false);
    expect(isResetPassed(null, now)).toBe(false);
  });
});

describe('QuotaSection', () => {
  const baseSnapshot: AntigravityQuotaSnapshot = {
    available: true,
    stale: true,
    fetchedAt: new Date(Date.now() - 3 * 3_600_000).toISOString(),
    error: 'Claude usage endpoint is rate limiting (HTTP 429)',
    groups: [
      {
        displayName: 'All models',
        buckets: [
          {
            bucketId: 'session',
            displayName: '5-hour session limit',
            window: '5h',
            remainingFraction: 0,
            resetTime: new Date(Date.now() - 30 * 60_000).toISOString(),
            multiplier: '2x',
          },
        ],
      },
    ],
    notes: [
      {
        label: 'Extra usage enabled',
        detail: '42% used',
        expiresAt: new Date(Date.now() + 2 * 3_600_000).toISOString(),
      },
    ],
  };

  it('shows cache age, error tooltip, refresh button, past-reset label, multiplier, notes, and Claude link', () => {
    const html = renderToStaticMarkup(
      <QuotaSection
        provider="claude"
        snapshot={baseSnapshot}
        stale={true}
        loading={false}
        onRefresh={vi.fn()}
      />,
    );
    expect(html).toContain('cached 3h ago');
    expect(html).toContain('title="Claude usage endpoint is rate limiting (HTTP 429)"');
    expect(html).toContain('aria-label="Refresh Claude quota"');
    expect(html).toContain('reset passed');
    expect(html).toContain('2x');
    expect(html).toContain('Extra usage enabled');
    expect(html).toContain('42% used');
    expect(html).toContain('https://claude.ai/settings/usage');
  });

  it('shows inline hint when OAuth token is expired', () => {
    const expired: AntigravityQuotaSnapshot = {
      ...baseSnapshot,
      error: 'Claude OAuth token expired; run `claude` to refresh',
    };
    const html = renderToStaticMarkup(
      <QuotaSection provider="claude" snapshot={expired} stale={true} />,
    );
    expect(html).toContain('Claude OAuth token expired');
  });

  it('omits Claude usage link for other providers and renders fresh without refresh button when omitted', () => {
    const fresh: AntigravityQuotaSnapshot = {
      ...baseSnapshot,
      stale: false,
      error: null,
      notes: [],
    };
    const html = renderToStaticMarkup(
      <QuotaSection provider="antigravity" snapshot={fresh} stale={false} />,
    );
    expect(html).toContain('fresh');
    expect(html).not.toContain('claude.ai/settings/usage');
    expect(html).not.toContain('Refresh Antigravity quota');
    expect(html).not.toContain('reset passed');
  });

  it('shows no inline expired hint for the neutral live-only message', () => {
    const liveOnly: AntigravityQuotaSnapshot = {
      ...baseSnapshot,
      error: 'Live usage updates while Claude Code is running',
    };
    const html = renderToStaticMarkup(
      <QuotaSection provider="claude" snapshot={liveOnly} stale={true} />,
    );
    expect(html).toContain('cached 3h ago');
    expect(html).toContain('title="Live usage updates while Claude Code is running"');
    expect(html).not.toMatch(/<p[\s>]/);
    expect(html.toLowerCase()).not.toContain('expired');
    expect(html.toLowerCase()).not.toContain('run `claude`');
  });
});
