import { describe, expect, it } from 'vitest';
import type { AntigravityQuotaSnapshot } from '../../api/types';
import { formatQuotaPercent, quotaMeter, quotaTone } from './quotaMeter';

const NOW = Date.parse('2026-12-21T00:00:00Z');
function snap(used: number[], available = true): AntigravityQuotaSnapshot {
  return {
    available,
    stale: false,
    error: null,
    groups: [
      {
        displayName: 'g',
        buckets: used.map((u, i) => ({
          window: i === 0 ? '5h' : 'weekly',
          displayName: `b${i}`,
          remainingFraction: 1 - u,
          resetTime: new Date(NOW + (i + 1) * 3_600_000).toISOString(),
        })),
      },
    ],
  } as unknown as AntigravityQuotaSnapshot;
}

describe('quota meter (P8-U3)', () => {
  it('maps thresholds: warn at 80%, danger at 95%', () => {
    expect(quotaTone(0.79)).toBe('ok');
    expect(quotaTone(0.8)).toBe('warn');
    expect(quotaTone(0.949)).toBe('warn');
    expect(quotaTone(0.95)).toBe('danger');
  });

  it('formats and clamps percent', () => {
    expect(formatQuotaPercent(0.824)).toBe('82%');
    expect(formatQuotaPercent(1.4)).toBe('100%');
    expect(formatQuotaPercent(-1)).toBe('0%');
  });

  it('uses the most used bucket and puts the reset time in the tooltip', () => {
    const meter = quotaMeter('claude', snap([0.3, 0.85]), NOW);
    expect(meter?.percent).toBe('85%');
    expect(meter?.tone).toBe('warn');
    expect(meter?.tooltip).toContain('Claude');
    expect(meter?.tooltip).toContain('Resets in 2h');
  });

  it('hides unavailable or empty providers', () => {
    expect(quotaMeter('codex', snap([0.1], false), NOW)).toBeNull();
    expect(quotaMeter('codex', null, NOW)).toBeNull();
    expect(quotaMeter('codex', { available: true, stale: false, error: null, groups: [] }, NOW)).toBeNull();
  });
});
