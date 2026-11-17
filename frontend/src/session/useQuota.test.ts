import { describe, expect, it } from 'vitest';
import type { AntigravityQuotaSnapshot } from '../api/types';
import { keepLastGood } from './useQuota';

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
