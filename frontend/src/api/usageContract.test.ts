import { describe, expect, it } from 'vitest';
import type {
  ProviderUsage,
  UsageHistory,
  UsageOverview,
  UsageProviderId,
  UsageStatus,
  UsageUpdatedEvent,
} from './usage';
import { DEFAULT_USAGE_PREFS, usageRoutes } from './usage';

import allOkFixture from '../test/fixtures/usage/all-ok.json';
import staleFixture from '../test/fixtures/usage/stale.json';
import refreshFailedFixture from '../test/fixtures/usage/refresh-failed.json';
import signInRequiredFixture from '../test/fixtures/usage/sign-in-required.json';
import groupedAntigravityFixture from '../test/fixtures/usage/grouped-antigravity.json';
import historyFixture from '../test/fixtures/usage/history.json';

const PROVIDER_IDS: readonly UsageProviderId[] = [
  'claude',
  'codex',
  'antigravity',
  'opencode-go',
];

const USAGE_STATUSES: readonly UsageStatus[] = [
  'ok',
  'stale',
  'refresh_failed',
  'sign_in_required',
  'not_configured',
];

function asProviderId(value: string): UsageProviderId {
  expect(PROVIDER_IDS).toContain(value);
  return value as UsageProviderId;
}

function asStatus(value: string): UsageStatus {
  expect(USAGE_STATUSES).toContain(value);
  return value as UsageStatus;
}

function assertOverviewShape(raw: typeof allOkFixture | typeof staleFixture | typeof refreshFailedFixture | typeof signInRequiredFixture | typeof groupedAntigravityFixture): UsageOverview {
  const providers: ProviderUsage[] = raw.providers.map((p) => ({
    ...p,
    id: asProviderId(p.id),
    status: asStatus(p.status),
  }));

  for (const p of providers) {
    if (p.status === 'ok') {
      expect(p.message).toBeNull();
    } else {
      expect(typeof p.message).toBe('string');
      expect((p.message ?? '').length).toBeGreaterThan(0);
    }

    let totalWindows = 0;
    for (const g of p.groups) {
      for (const w of g.windows) {
        totalWindows += 1;
        expect(w.used_fraction).toBeGreaterThanOrEqual(0);
        expect(w.used_fraction).toBeLessThanOrEqual(1);
      }
    }

    if (totalWindows === 0) {
      expect(p.headline).toBeNull();
    } else {
      expect(p.headline).not.toBeNull();
      const group = p.groups.find((g) => g.label === p.headline?.group);
      expect(group).toBeDefined();
      const win = group?.windows.find((w) => w.id === p.headline?.window_id);
      expect(win).toBeDefined();
    }
  }

  return { providers } satisfies UsageOverview;
}

describe('E9 Q0 usage contract fixtures & routes', () => {
  it('validates all-ok fixture', () => {
    const overview = assertOverviewShape(allOkFixture);
    expect(overview.providers.map((p) => p.id)).toEqual([
      'claude',
      'codex',
      'antigravity',
      'opencode-go',
    ]);
  });

  it('validates stale, refresh-failed, sign-in-required, and grouped-antigravity fixtures', () => {
    const stale = assertOverviewShape(staleFixture);
    expect(stale.providers.some((p) => p.status === 'stale')).toBe(true);

    const failed = assertOverviewShape(refreshFailedFixture);
    expect(failed.providers.some((p) => p.status === 'refresh_failed')).toBe(true);
    expect(failed.providers.some((p) => p.status === 'not_configured')).toBe(true);

    const signIn = assertOverviewShape(signInRequiredFixture);
    expect(signIn.providers.every((p) => p.status === 'sign_in_required')).toBe(true);

    const grouped = assertOverviewShape(groupedAntigravityFixture);
    expect(grouped.providers).toHaveLength(1);
    expect(grouped.providers[0]?.groups.map((g) => g.label)).toEqual([
      'Claude/GPT',
      'Gemini',
    ]);
  });

  it('validates history fixture and WS event shape', () => {
    const history = historyFixture satisfies UsageHistory;
    expect(history.points.length).toBeGreaterThan(0);
    for (const pt of history.points) {
      expect(pt.used_fraction).toBeGreaterThanOrEqual(0);
      expect(pt.used_fraction).toBeLessThanOrEqual(1);
    }

    const evt = {
      type: 'usage_updated',
      provider: 'opencode-go',
    } satisfies UsageUpdatedEvent;
    expect(evt.type).toBe('usage_updated');
  });

  it('produces exact route strings and default prefs', () => {
    expect(usageRoutes.overview()).toBe('/api/usage');
    expect(usageRoutes.refreshAll()).toBe('/api/usage/refresh');
    expect(usageRoutes.refresh('opencode-go')).toBe('/api/usage/opencode-go/refresh');
    expect(
      usageRoutes.history({ provider: 'claude', window: '5h' }),
    ).toBe('/api/usage/history?provider=claude&window=5h');
    expect(
      usageRoutes.history({
        provider: 'codex',
        window: 'weekly',
        since: '2026-12-16T00:00:00Z',
      }),
    ).toBe('/api/usage/history?provider=codex&window=weekly&since=2026-12-16T00%3A00%3A00Z');

    expect(DEFAULT_USAGE_PREFS).toEqual({
      mode: 'used',
      hidden: [],
      order: ['claude', 'codex', 'antigravity', 'opencode-go'],
    });
  });
});
