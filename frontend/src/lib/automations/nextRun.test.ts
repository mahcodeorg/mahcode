import { describe, expect, it } from 'vitest';
import { absoluteRunTime, formatNextRun, formatRunDateTime, relativeUntil, runDuration } from './nextRun';

// Thursday 2026-11-12 08:35 UTC.
const NOW = Date.UTC(2026, 10, 12, 8, 35);
const at = (minutes: number) => new Date(NOW + minutes * 60_000).toISOString();

describe('next run formatting', () => {
  it('relative spans', () => {
    expect(relativeUntil(at(25), NOW)).toBe('in 25 min');
    expect(relativeUntil(at(0.2), NOW)).toBe('now');
    expect(relativeUntil(at(190), NOW)).toBe('in 3 h 10 min');
    expect(relativeUntil(at(120), NOW)).toBe('in 2 h');
    expect(relativeUntil(at(3 * 1440), NOW)).toBe('in 3 days');
    expect(relativeUntil(at(-5), NOW)).toBe('5 min ago');
    expect(relativeUntil('garbage', NOW)).toBe('');
  });

  it('absolute labels by distance', () => {
    expect(absoluteRunTime(at(25), NOW, 'UTC')).toBe('Today 09:00');
    expect(absoluteRunTime(at(24 * 60 + 25), NOW, 'UTC')).toBe('Tomorrow 09:00');
    expect(absoluteRunTime(at(24 * 60 * 1 + 25 + 1440), NOW, 'UTC')).toBe('Sat 09:00');
    expect(absoluteRunTime(at(24 * 60 * 10), NOW, 'UTC')).toBe('Nov 22 08:35');
  });

  it('list label combines both, in the given zone', () => {
    expect(formatNextRun(at(25), NOW, 'UTC')).toBe('in 25 min · Today 09:00');
    expect(formatNextRun(at(25), NOW, 'Asia/Tokyo')).toBe('in 25 min · Today 18:00');
    expect(formatNextRun(null, NOW)).toBe('Not scheduled');
  });

  it('full date-time and durations', () => {
    expect(formatRunDateTime('2026-11-14T09:00:00Z', 'UTC')).toBe('Sat, Nov 14, 09:00');
    expect(runDuration('2026-11-14T09:00:00Z', '2026-11-14T09:03:05Z')).toBe('3m 05s');
    expect(runDuration('2026-11-14T09:00:00Z', null)).toBe('');
  });
});
