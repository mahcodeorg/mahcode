import { describe, expect, it } from 'vitest';
import type { UsageHistory, UsageHistoryPoint } from '../../api/usage';
import historyFixture from '../../test/fixtures/usage/history.json';
import {
  filterRange,
  formatAxisDate,
  formatTooltipTime,
  historySummary,
  nearestPointIndex,
  toChartPath,
} from './usageHistoryModel';

const NOW_MS = Date.parse('2026-12-23T01:50:00Z');
const DAY_MS = 24 * 60 * 60 * 1000;
const HOUR_MS = 60 * 60 * 1000;
const fixturePoints = (historyFixture as UsageHistory).points;

describe('usageHistoryModel', () => {
  it('filters points by trailing 7d / 30d boundaries and sorts ascending by timestamp', () => {
    const sevenDaysAgo = new Date(NOW_MS - 7 * DAY_MS).toISOString();
    const justBeforeSevenDays = new Date(NOW_MS - 7 * DAY_MS - 1).toISOString();
    const futurePoint = new Date(NOW_MS + 1).toISOString();
    const points: UsageHistoryPoint[] = [
      { t: futurePoint, used_fraction: 0.9 },
      { t: '2026-12-20T00:00:00Z', used_fraction: 0.5 },
      { t: sevenDaysAgo, used_fraction: 0.1 },
      { t: justBeforeSevenDays, used_fraction: 0.2 },
      { t: 'not-a-date', used_fraction: 0.4 },
    ];

    const filtered7 = filterRange(points, 7, NOW_MS);
    expect(filtered7).toEqual([
      { t: sevenDaysAgo, used_fraction: 0.1 },
      { t: '2026-12-20T00:00:00Z', used_fraction: 0.5 },
    ]);

    const filtered30 = filterRange(points, 30, NOW_MS);
    expect(filtered30.map((p) => p.t)).toEqual([
      justBeforeSevenDays,
      sevenDaysAgo,
      '2026-12-20T00:00:00Z',
    ]);

    // In history.json, the first point is 2026-12-16T00:00:00Z (> 7d before 2026-12-23T01:50:00Z)
    expect(filterRange(fixturePoints, 7, NOW_MS)).toHaveLength(3);
    expect(filterRange(fixturePoints, 30, NOW_MS)).toHaveLength(4);
  });

  it('splits SVG path into separate M segments when gap exceeds 6 hours', () => {
    const fromMs = Date.parse('2026-12-22T00:00:00Z');
    const toMs = Date.parse('2026-12-23T00:00:00Z');
    const points: UsageHistoryPoint[] = [
      { t: '2026-12-22T00:00:00Z', used_fraction: 0.2 },
      { t: new Date(fromMs + 6 * HOUR_MS).toISOString(), used_fraction: 0.4 }, // exactly 6h -> connected
      { t: new Date(fromMs + 13 * HOUR_MS).toISOString(), used_fraction: 0.6 }, // +7h -> new M
      { t: new Date(fromMs + 18 * HOUR_MS).toISOString(), used_fraction: 0.8 }, // +5h -> connected
    ];

    const result = toChartPath(points, {
      width: 240,
      height: 100,
      mode: 'used',
      fromMs,
      toMs,
    });

    expect(result.points).toHaveLength(4);
    expect(result.d).toBe('M 0 80 L 60 60 M 130 40 L 180 20');
    expect(result.areaD).toBe(
      'M 0 100 L 0 80 L 60 60 L 60 100 Z M 130 100 L 130 40 L 180 20 L 180 100 Z',
    );
  });

  it('inverts y coordinates in left mode', () => {
    const fromMs = Date.parse('2026-12-22T00:00:00Z');
    const toMs = Date.parse('2026-12-23T00:00:00Z');
    const points: UsageHistoryPoint[] = [
      { t: '2026-12-22T00:00:00Z', used_fraction: 0.2 },
      { t: '2026-12-22T03:00:00Z', used_fraction: 0.75 },
    ];

    const left = toChartPath(points, {
      width: 240,
      height: 100,
      mode: 'left',
      fromMs,
      toMs,
    });

    expect(left.points[0]!.displayFraction).toBeCloseTo(0.8);
    expect(left.points[0]!.y).toBeCloseTo(20);
    expect(left.points[1]!.displayFraction).toBeCloseTo(0.25);
    expect(left.points[1]!.y).toBeCloseTo(75);
  });

  it('computes latest, peak, and average used summary values', () => {
    const summary = historySummary(fixturePoints);
    expect(summary.count).toBe(4);
    expect(summary.latest).toBeCloseTo(0.42);
    expect(summary.peak).toBeCloseTo(0.58);
    expect(summary.average).toBeCloseTo((0.12 + 0.34 + 0.58 + 0.42) / 4);
  });

  it('handles empty inputs gracefully', () => {
    expect(filterRange([], 7, NOW_MS)).toEqual([]);
    expect(
      toChartPath([], {
        width: 240,
        height: 100,
        mode: 'used',
        fromMs: NOW_MS - 7 * DAY_MS,
        toMs: NOW_MS,
      }),
    ).toEqual({ d: '', areaD: '', points: [] });
    expect(historySummary([])).toEqual({
      latest: null,
      peak: null,
      average: null,
      count: 0,
    });
    expect(nearestPointIndex([], 50)).toBeNull();
  });

  it('formats axis dates and tooltip timestamps without a hardcoded UTC suffix', () => {
    const sampleMs = Date.parse('2026-12-16T05:07:00Z');
    expect(formatAxisDate(sampleMs, 'UTC')).toBe('Dec 16');
    const tooltip = formatTooltipTime(sampleMs, 'UTC');
    expect(tooltip).toBe('Dec 16, 05:07');
    expect(tooltip).not.toContain('UTC');
  });
});
