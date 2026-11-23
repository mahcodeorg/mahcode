import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';
import { contextView } from '../../session/telemetry';
import { TelemetryPanel, type TelemetryPanelData } from './TelemetryPanel';

const baseData = (over: Partial<TelemetryPanelData> = {}): TelemetryPanelData => ({
  view: contextView(42_000, 200_000, null),
  usage: {
    input_tokens: 42_000,
    output_tokens: 1_200,
    reasoning_tokens: 0,
    cache_read_tokens: 10_000,
    cache_write_tokens: 0,
  },
  live: { compaction: null, watchdog: null },
  model: 'claude-sonnet-5-5',
  agent: 'coder',
  projectPath: '/Users/nc/work/mahcode',
  running: false,
  compacting: false,
  turnStartedAt: null,
  createdAt: null,
  subagents: { total: 0, running: 0 },
  connected: true,
  quota: null,
  ...over,
});

const render = (d: TelemetryPanelData) =>
  renderToStaticMarkup(
    <TelemetryPanel
      data={d}
      pinned={false}
      canPin={true}
      onTogglePin={() => undefined}
      onClose={() => undefined}
      onCompact={() => undefined}
      onWatchdog={() => undefined}
    />,
  );

describe('TelemetryPanel quotas', () => {
  const claudeSnapshot: any = {
    available: true,
    stale: false,
    fetchedAt: '2026-11-16T17:00:00Z',
    error: null,
    groups: [
      {
        displayName: 'All models',
        buckets: [
          { bucketId: 'session', displayName: '5-hour session limit', window: '5h', remainingFraction: 0.42, resetTime: new Date(Date.now() + 120 * 60_000 + 30_000).toISOString() },
          { bucketId: 'weekly_all', displayName: 'Weekly limit', window: 'weekly', remainingFraction: 0.51, resetTime: new Date(Date.now() + (4 * 24 + 8) * 3_600_000 + 30_000).toISOString() },
        ],
      },
      { displayName: 'Fable only', buckets: [{ bucketId: 'weekly_scoped', displayName: 'Weekly limit', window: 'weekly', remainingFraction: 1, resetTime: null }] },
    ],
  };

  it('hides the Quotas section when quota is null or unavailable', () => {
    expect(render(baseData({ quota: null }))).not.toContain('Quotas');
    expect(
      render(
        baseData({
          quota: { provider: 'claude', snapshot: { ...claudeSnapshot, available: false, groups: [] }, stale: false },
        }),
      ),
    ).not.toContain('Quotas');
  });

  it('renders Claude quota limits inside the Quotas section', () => {
    const html = render(
      baseData({
        model: 'claude-code/opus',
        quota: { provider: 'claude', snapshot: claudeSnapshot, stale: false },
      }),
    );
    expect(html).toContain('Quotas');
    expect(html).toContain('Claude quota');
    expect(html).not.toContain('Antigravity quota');
    expect(html).toContain('All models');
    expect(html).toContain('Fable only');
    expect(html).toContain('58% used');
    expect(html).toContain('49% used');
    expect(html).toContain('0% used');
    expect(html).toContain('2h');
    expect(html).toContain('aria-label="Claude quota buckets"');
  });

  it('renders OpenCode Go quota buckets', () => {
    const snapshot: any = {
      available: true,
      stale: false,
      fetchedAt: '2026-11-17T12:50:47Z',
      error: null,
      groups: [
        { displayName: 'OpenCode Go', buckets: [{ bucketId: 'weekly', displayName: 'Weekly', window: 'weekly', remainingFraction: 0.59, resetTime: null }] },
        { displayName: 'GLM-5.3-Flash', buckets: [{ bucketId: 'monthly-model-cap', displayName: 'Monthly model cap', window: 'monthly', remainingFraction: 1 }] },
      ],
    };
    const html = render(
      baseData({
        model: 'opencode-go/glm-5.3-flash#high',
        quota: { provider: 'opencode', snapshot, stale: false },
      }),
    );
    expect(html).toContain('Quotas');
    expect(html).toContain('aria-label="OpenCode Go buckets"');
    expect(html).toContain('GLM-5.3-Flash');
    expect(html).toContain('41% used');
  });

  it('renders Antigravity quota bars, reset times, and cached indicator', () => {
    const quotaSnapshot: any = {
      available: true,
      stale: false,
      fetchedAt: '2026-11-15T20:00:00Z',
      error: null,
      groups: [
        {
          displayName: 'Gemini Models',
          buckets: [
            {
              bucketId: 'gemini-weekly',
              displayName: 'Weekly Limit Remaining',
              description: 'You have used some of your weekly limit, it will fully refresh in 5 days, 17 hours.',
              window: 'weekly',
              remainingFraction: 0.62386996,
              resetTime: new Date(Date.now() + (5 * 24 + 17) * 3_600_000 + 30_000).toISOString(),
            },
            {
              bucketId: 'gemini-5h',
              displayName: 'Five Hour Limit Remaining',
              description: '...refresh in 1 hour, 38 minutes.',
              window: '5h',
              remainingFraction: 0.19619854,
              resetTime: new Date(Date.now() + 98 * 60_000 + 30_000).toISOString(),
            },
          ],
        },
      ],
    };
    const fresh = render(baseData({ model: 'antigravity/gemini-3.8-flash-high', quota: { snapshot: quotaSnapshot, stale: false } }));
    expect(fresh).toContain('Antigravity quota');
    expect(fresh).toContain('Gemini Models');
    expect(fresh).toContain('>Weekly<');
    expect(fresh).toContain('>5-hour<');
    expect(fresh).toContain('5d 17h');
    expect(fresh).toContain('1h 38m');
    expect(fresh).toContain('38% used');
    expect(fresh).toContain('80% used');
    expect(fresh).not.toContain('cached');

    const stale = render(baseData({ model: 'antigravity/gemini-3.8-flash-high', quota: { snapshot: quotaSnapshot, stale: true } }));
    expect(stale).toContain('cached');
  });
});
