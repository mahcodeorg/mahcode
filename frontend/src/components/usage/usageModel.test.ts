import { describe, expect, it } from 'vitest';
import type { UsageOverview, UsagePrefs } from '../../api/usage';
import { DEFAULT_USAGE_PREFS } from '../../api/usage';
import allOkFixture from '../../test/fixtures/usage/all-ok.json';
import refreshFailedFixture from '../../test/fixtures/usage/refresh-failed.json';
import {
  displayFraction,
  formatPercent,
  groupSummary,
  headlineWindow,
  orderedProviders,
  resetIn,
  rowTone,
  shortGroupLabel,
  statusText,
  worstProvider,
} from './usageModel';

const allOk = allOkFixture as UsageOverview;
const refreshFailed = refreshFailedFixture as UsageOverview;

describe('usageModel', () => {
  it('orders providers by prefs.order, drops hidden, and hides not_configured unless only state', () => {
    const prefs: UsagePrefs = {
      mode: 'used',
      hidden: ['codex'],
      order: ['opencode-go', 'antigravity', 'claude', 'codex'],
    };
    const result = orderedProviders(allOk, prefs);
    expect(result.map((p) => p.id)).toEqual(['opencode-go', 'antigravity', 'claude']);

    // refresh-failed fixture has codex (refresh_failed) and opencode-go (not_configured)
    expect(orderedProviders(refreshFailed, DEFAULT_USAGE_PREFS).map((p) => p.id)).toEqual([
      'codex',
    ]);

    // When only not_configured remains, keep it visible
    const onlyNotConfigured = orderedProviders(refreshFailed, {
      ...DEFAULT_USAGE_PREFS,
      hidden: ['codex'],
    });
    expect(onlyNotConfigured.map((p) => p.id)).toEqual(['opencode-go']);
  });

  it('computes displayFraction and formatPercent for used and left modes', () => {
    expect(displayFraction(0.39, 'used')).toBeCloseTo(0.39);
    expect(displayFraction(0.39, 'left')).toBeCloseTo(0.61);
    expect(formatPercent(displayFraction(0.39, 'left'))).toBe('61%');
    expect(formatPercent(displayFraction(1.2, 'used'))).toBe('100%');
    expect(formatPercent(displayFraction(-0.1, 'used'))).toBe('0%');
    expect(displayFraction(Number.NaN, 'used')).toBe(0);
    expect(displayFraction(Number.POSITIVE_INFINITY, 'used')).toBe(0);
    expect(displayFraction(Number.NaN, 'left')).toBe(1);
  });

  it('guards NaN fractions in groupSummary and worstProvider', () => {
    const nanOverview: UsageOverview = {
      providers: [
        {
          id: 'claude',
          label: 'Claude',
          plan: null,
          status: 'ok',
          message: null,
          fetched_at: null,
          can_refresh: false,
          groups: [
            {
              label: 'A',
              windows: [{ id: '5h', label: '5h', used_fraction: Number.NaN, resets_at: null }],
            },
            {
              label: 'B',
              windows: [{ id: '5h', label: '5h', used_fraction: 0.4, resets_at: null }],
            },
          ],
          headline: { group: 'A', window_id: '5h' },
        },
        {
          id: 'codex',
          label: 'Codex',
          plan: null,
          status: 'ok',
          message: null,
          fetched_at: null,
          can_refresh: false,
          groups: [
            {
              label: 'System default',
              windows: [{ id: '5h', label: '5h', used_fraction: 0.3, resets_at: null }],
            },
          ],
          headline: { group: 'System default', window_id: '5h' },
        },
      ],
    };

    const summary = groupSummary(nanOverview.providers[0]!, 'used');
    expect(summary[0]!.usedFraction).toBe(0);
    expect(summary[1]!.usedFraction).toBeCloseTo(0.4);
    expect(worstProvider(nanOverview, DEFAULT_USAGE_PREFS)?.id).toBe('codex');
  });

  it('resolves headlineWindow', () => {
    const codex = allOk.providers.find((p) => p.id === 'codex')!;
    expect(headlineWindow(codex)?.id).toBe('weekly');

    const failed = refreshFailed.providers[0]!;
    expect(headlineWindow(failed)).toBeNull();
  });

  it('maps statusText for all statuses', () => {
    expect(statusText('ok')).toBe('OK');
    expect(statusText('stale')).toBe('Stale');
    expect(statusText('refresh_failed')).toBe('Refresh failed');
    expect(statusText('sign_in_required')).toBe('Sign-in expired');
    expect(statusText('not_configured')).toBe('Not configured');
  });

  it('computes groupSummary for grouped providers and skips single-group providers', () => {
    const claude = allOk.providers.find((p) => p.id === 'claude')!;
    expect(groupSummary(claude, 'used')).toEqual([]);

    const antigravity = allOk.providers.find((p) => p.id === 'antigravity')!;
    expect(groupSummary(antigravity, 'used')).toEqual([
      {
        label: 'Claude/GPT',
        usedFraction: 0.85,
        displayFraction: 0.85,
        percent: '85%',
        tone: 'warn',
      },
      {
        label: 'Gemini',
        usedFraction: 0.22,
        displayFraction: 0.22,
        percent: '22%',
        tone: 'ok',
      },
    ]);
    expect(groupSummary(antigravity, 'left').map((g) => g.percent)).toEqual(['15%', '78%']);
  });

  it('shortens group labels and skips inline summary when an All models group exists', () => {
    expect(shortGroupLabel('Claude and GPT models')).toBe('Claude/GPT');
    expect(shortGroupLabel('Gemini Models')).toBe('Gemini');
    expect(shortGroupLabel('Custom models')).toBe('Custom');

    const realAntigravity = {
      ...allOk.providers.find((p) => p.id === 'antigravity')!,
      groups: [
        {
          label: 'Gemini Models',
          windows: [{ id: 'weekly', label: 'Weekly', used_fraction: 0.28, resets_at: null }],
        },
        {
          label: 'Claude and GPT models',
          windows: [{ id: 'weekly', label: 'Weekly', used_fraction: 1, resets_at: null }],
        },
      ],
    };
    expect(groupSummary(realAntigravity, 'used').map((g) => g.label)).toEqual([
      'Gemini',
      'Claude/GPT',
    ]);

    const realClaude = {
      ...allOk.providers.find((p) => p.id === 'claude')!,
      groups: [
        {
          label: 'All models',
          windows: [{ id: 'weekly', label: 'Weekly', used_fraction: 0.4, resets_at: null }],
        },
        {
          label: 'Fable only',
          windows: [{ id: 'weekly', label: 'Weekly', used_fraction: 0, resets_at: null }],
        },
      ],
    };
    expect(groupSummary(realClaude, 'used')).toEqual([]);
  });

  it('maps rowTone thresholds at 0.79, 0.8, and 0.95', () => {
    expect(rowTone(0.79)).toBe('ok');
    expect(rowTone(0.8)).toBe('warn');
    expect(rowTone(0.95)).toBe('danger');
  });

  it('formats resetIn deterministically with nowMs', () => {
    const now = Date.parse('2026-12-23T01:50:00Z');
    expect(resetIn('2026-12-26T21:50:00Z', now)).toBe('3d 20h');
    expect(resetIn(null, now)).toBeNull();
  });

  it('worstProvider picks attention-needing providers first, then highest headline used fraction', () => {
    expect(worstProvider(allOk, DEFAULT_USAGE_PREFS)?.id).toBe('antigravity');

    const withFailed: UsageOverview = {
      providers: allOk.providers.map((p) =>
        p.id === 'codex'
          ? { ...p, status: 'refresh_failed', groups: [], headline: null }
          : p,
      ),
    };
    expect(worstProvider(withFailed, DEFAULT_USAGE_PREFS)?.id).toBe('codex');

    const withSignIn: UsageOverview = {
      providers: allOk.providers.map((p) =>
        p.id === 'claude'
          ? { ...p, status: 'sign_in_required', groups: [], headline: null }
          : p,
      ),
    };
    expect(worstProvider(withSignIn, DEFAULT_USAGE_PREFS)?.id).toBe('claude');

    expect(
      worstProvider(allOk, {
        ...DEFAULT_USAGE_PREFS,
        hidden: ['claude', 'codex', 'antigravity', 'opencode-go'],
      }),
    ).toBeNull();
  });
});
