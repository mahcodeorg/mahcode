import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';
import { contextView } from '../../../session/telemetry';
import { OverviewCard, type OverviewData } from './OverviewCard';

const data = (over: Partial<OverviewData> = {}): OverviewData => ({
  changes: { added: 452, removed: 3, edits: 4, lastCallId: 'e4' },
  subagents: [
    { callId: 's1', agent: 'reviewer', task: 'Review the diff', state: 'running', ref: { sessionId: 'c1' } },
    { callId: 's2', agent: 'coder', task: 'Fix it', state: 'completed', ref: { sessionId: 'c2' } },
  ],
  mcp: {
    data: [
      { name: 'github', source: 'mahcode global', status: 'connected; discovered 12 tools' },
      { name: 'linear', source: 'claude global', status: 'unavailable: timeout' },
      { name: 'a', source: 's', status: 'connected; discovered 1 tools' },
      { name: 'b', source: 's', status: 'connected; discovered 2 tools' },
      { name: 'c', source: 's', status: 'connected; discovered 3 tools' },
    ],
    loading: false,
    error: null,
    reload: () => undefined, refresh: () => undefined,
  },
  modelLabel: 'Claude Sonnet',
  selectedModel: 'claude-sonnet-5-5',
  quota: null,
  context: contextView(42_000, 200_000, null),
  ...over,
});

const render = (d: OverviewData, mode: 'floating' | 'popover' = 'floating') =>
  renderToStaticMarkup(<OverviewCard data={d} mode={mode} onJumpToChange={() => undefined} onOpenChild={() => undefined} onCollapse={() => undefined} />);

describe('OverviewCard', () => {
  it('renders changes, subagent counts, four MCP rows with see-all, and the footer', () => {
    const html = render(data());
    expect(html).toContain('+452');
    expect(html).toContain('−3');
    expect(html).toContain('1 running');
    expect(html).toContain('12 tools');
    expect(html).toContain('See all (5)');
    expect(html).not.toContain('>c<');
    expect(html).toContain('Claude Sonnet');
    expect(html).toContain('21');
    expect(html).toContain('aria-label="Collapse overview"');
  });

  it('shows empty and loading states', () => {
    const html = render(
      data({
        changes: { added: 0, removed: 0, edits: 0, lastCallId: null },
        subagents: [],
        mcp: { data: null, loading: true, error: null, reload: () => undefined, refresh: () => undefined },
      }),
      'popover',
    );
    expect(html).toContain('No edits yet');
    expect(html).toContain('None');
    expect(html).toContain('Loading…');
    expect(html).not.toContain('Collapse overview');
    expect(html).toContain('Refresh overview');
  });

  it('shows not-started servers as grey with a Check now action', () => {
    const html = render(
      data({
        mcp: {
          data: [{ name: 'yab-browser', source: 'claude global', status: 'not started' }],
          loading: false,
          error: null,
          reload: () => undefined,
          refresh: () => undefined,
        },
      }),
    );
    expect(html).toContain('yab-browser');
    expect(html).toContain('not started');
    expect(html).toContain('aria-label="Not started"');
    expect(html).toContain('bg-faint');
    expect(html).toContain('Check now');
    expect(html).not.toContain('connected</span>');
  });

  it('shows a checking state instead of Check now while a live check runs', () => {
    const html = render(
      data({
        mcp: {
          data: [{ name: 'yab-browser', source: 'claude global', status: 'not started' }],
          loading: true,
          checking: true,
          error: null,
          reload: () => undefined,
          refresh: () => undefined,
        },
      }),
    );
    expect(html).toContain('Checking…');
    expect(html).not.toContain('Check now');
  });

  describe('Claude quota section', () => {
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

    it('renders Claude title and limits for a claude-code model', () => {
      const html = render(
        data({ selectedModel: 'claude-code/opus', quota: { provider: 'claude', snapshot: claudeSnapshot, stale: false } }),
      );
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

    it('is hidden when the Claude snapshot is unavailable', () => {
      const html = render(
        data({
          selectedModel: 'claude-code/opus',
          quota: { provider: 'claude', snapshot: { ...claudeSnapshot, available: false, groups: [] }, stale: false },
        }),
      );
      expect(html).not.toContain('Claude quota');
    });
  });

  describe('OpenCode Go quota section', () => {
    it('renders the OpenCode Go label and API groups', () => {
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
        data({ selectedModel: 'opencode-go/glm-5.3-flash#high', quota: { provider: 'opencode', snapshot, stale: false } }),
      );
      expect(html).toContain('aria-label="OpenCode Go buckets"');
      expect(html).toContain('GLM-5.3-Flash');
      expect(html).toContain('41% used');
    });
  });

  describe('Antigravity quota section', () => {
    const antigravityData = (snapshot: any, stale = false) =>
      data({
        modelLabel: 'Gemini 3.8 Flash',
        selectedModel: 'antigravity/gemini-3.8-flash-high',
        quota: { snapshot, stale },
      });

    const quotaSnapshot = (available = true): any => ({
      available,
      stale: false,
      fetchedAt: '2026-11-15T20:00:00Z',
      error: null,
      groups: [
        {
          displayName: 'Gemini Models',
          description: 'Models within this group: Gemini 4 Hydrogen, Gemini 3.8 Flash',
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
    });

    it('is hidden for a non-antigravity model', () => {
      const html = render(data({ selectedModel: 'claude-sonnet-5-5', quota: null }));
      expect(html).not.toContain('Antigravity quota');
    });

    it('is hidden when available is false (no error state)', () => {
      const html = render(antigravityData({ ...quotaSnapshot(false), groups: [] }));
      expect(html).not.toContain('Antigravity quota');
      expect(html).not.toContain('error');
      expect(html).not.toContain('Couldn’t');
    });

    it('shows condensed line bars and compact reset times for an antigravity model', () => {
      const html = render(antigravityData(quotaSnapshot()));
      expect(html).toContain('Antigravity quota');
      expect(html).toContain('Gemini Models');
      expect(html).toContain('>Weekly<');
      expect(html).toContain('>5-hour<');
      expect(html).toContain('5d 17h');
      expect(html).toContain('1h 38m');
      expect(html).toContain('38% used');
      expect(html).toContain('80% used');
      expect(html).toContain('role="progressbar"');
      expect(html).toContain('aria-valuenow="38"');
      expect(html).toContain('aria-valuenow="80"');
      expect(html).toContain('aria-label="Weekly Limit Remaining"');
      expect(html).toContain('aria-label="Five Hour Limit Remaining"');
      expect(html).toContain('title="You have used some of your weekly limit, it will fully refresh in 5 days, 17 hours."');
      expect(html).not.toContain('>You have used some of your weekly limit');
      expect(html).not.toContain('>...refresh in 1 hour, 38 minutes.<');
      expect(html).not.toContain('<svg width="16" height="16"');
      expect(html).not.toContain('cached');
    });

    it('shows a subtle cached hint when stale', () => {
      const html = render(antigravityData(quotaSnapshot(), true));
      expect(html).toContain('cached');
    });
  });
});
