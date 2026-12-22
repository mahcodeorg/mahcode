import { describe, expect, it, vi } from 'vitest';
import type { ApiClient } from '../api/http';
import type { AntigravityQuotaSnapshot } from '../api/types';
import { fetchQuota, keepLastGood, quotaFetchModel } from './useQuota';
import { quotaRows } from './quotaModel';

const snap = (available: boolean, stale = false): AntigravityQuotaSnapshot => ({
  available,
  stale,
  error: available ? null : 'Claude usage endpoint is rate limiting (HTTP 429)',
  groups: available ? [{ displayName: 'All models', buckets: [] }] : [],
});

describe('keepLastGood', () => {
  it('keeps the previous data (marked stale) when the new snapshot is unavailable', () => {
    const kept = keepLastGood(snap(true), snap(false));
    expect(kept.available).toBe(true);
    expect(kept.stale).toBe(true);
    expect(kept.groups).toHaveLength(1);
  });

  it('takes the new snapshot when it is available or nothing was shown yet', () => {
    expect(keepLastGood(snap(true), snap(true, false)).stale).toBe(false);
    expect(keepLastGood(null, snap(false)).available).toBe(false);
  });
});

describe('OpenCode Go quota fetch', () => {
  const opencodeSnap: AntigravityQuotaSnapshot = {
    available: true,
    stale: false,
    error: null,
    groups: [
      {
        displayName: 'OpenCode Go',
        buckets: [
          { bucketId: 'rolling', displayName: 'Rolling (5h)', window: 'rolling', remainingFraction: 0, resetTime: '2026-11-17T12:59:37.000Z' },
          { bucketId: 'weekly', displayName: 'Weekly', window: 'weekly', remainingFraction: 0.59, resetTime: '2026-11-23T00:00:00.000Z' },
        ],
      },
      { displayName: 'GLM-5.3-Flash', buckets: [{ bucketId: 'monthly-model-cap', displayName: 'Monthly model cap', window: 'monthly', remainingFraction: 1 }] },
    ],
  } as AntigravityQuotaSnapshot;

  const mockApi = () => {
    const getOpenCodeQuota = vi.fn(async () => opencodeSnap);
    const api = { getOpenCodeQuota, getClaudeQuota: vi.fn(), getAntigravityQuota: vi.fn() } as unknown as ApiClient;
    return { api, getOpenCodeQuota };
  };

  it('passes the full model id and maps groups to rows', async () => {
    const { api, getOpenCodeQuota } = mockApi();
    const snap = await fetchQuota(api, 'opencode', quotaFetchModel('opencode-go/glm-5.3-flash#high'));
    expect(getOpenCodeQuota).toHaveBeenCalledWith('opencode-go/glm-5.3-flash#high');
    expect(quotaRows(snap)).toHaveLength(3);
  });

  it('changes the fetch key (and request) when switching opencode-go models', async () => {
    const a = quotaFetchModel('opencode-go/glm-5.3-flash#high');
    const b = quotaFetchModel('opencode-go/kimi-k3');
    expect(a).not.toBe(b);
    const { api, getOpenCodeQuota } = mockApi();
    await fetchQuota(api, 'opencode', a);
    await fetchQuota(api, 'opencode', b);
    expect(getOpenCodeQuota).toHaveBeenLastCalledWith('opencode-go/kimi-k3');
    expect(getOpenCodeQuota).toHaveBeenCalledTimes(2);
  });

  it('keeps account-wide providers independent of the model id', () => {
    expect(quotaFetchModel('claude-code/opus')).toBeNull();
    expect(quotaFetchModel('antigravity/gemini-3.8-flash-high')).toBeNull();
  });
});

describe('codex quota', () => {
  it('routes codex models to the codex quota endpoint', async () => {
    const getCodexQuota = vi.fn().mockResolvedValue(snap(true));
    const api = { getCodexQuota, getClaudeQuota: vi.fn(), getAntigravityQuota: vi.fn(), getOpenCodeQuota: vi.fn() } as unknown as ApiClient;
    await fetchQuota(api, 'codex', 'codex/gpt-5.5#xhigh');
    expect(getCodexQuota).toHaveBeenCalledOnce();
    expect(quotaFetchModel('codex/gpt-5.5')).toBeNull();
  });
});

describe('claude force refresh', () => {
  it('forwards the force flag to getClaudeQuota', async () => {
    const getClaudeQuota = vi.fn().mockResolvedValue(snap(true));
    const api = { getClaudeQuota, getCodexQuota: vi.fn(), getAntigravityQuota: vi.fn(), getOpenCodeQuota: vi.fn() } as unknown as ApiClient;
    await fetchQuota(api, 'claude', null, false);
    expect(getClaudeQuota).toHaveBeenLastCalledWith(false);
    await fetchQuota(api, 'claude', null, true);
    expect(getClaudeQuota).toHaveBeenLastCalledWith(true);
  });

  it('preserves the error reason when keeping the last good snapshot', () => {
    const kept = keepLastGood(snap(true), snap(false));
    expect(kept.available).toBe(true);
    expect(kept.stale).toBe(true);
    expect(kept.error).toBe('Claude usage endpoint is rate limiting (HTTP 429)');
  });
});
