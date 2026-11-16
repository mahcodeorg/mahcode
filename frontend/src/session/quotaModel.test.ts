import { describe, expect, it } from 'vitest';
import type { AntigravityGroup } from '../api/types';
import {
  bucketLabel,
  bucketTone,
  formatResetIn,
  isAntigravityModel,
  quotaRows,
  type QuotaRow,
} from './quotaModel';

const group = (name: string, buckets: any[]): AntigravityGroup => ({ displayName: name, buckets });

const snap = (groups: AntigravityGroup[]): { groups: AntigravityGroup[] } => ({ groups });

describe('quotaModel', () => {
  describe('isAntigravityModel', () => {
    it.each([
      ['antigravity/gemini-3.8-flash-high', true],
      ['agy/gemini-3.8-flash-high', true],
      ['ANTIGRAVITY/gemini-3.8-flash', true],
      ['agy/', true],
      ['antigravity/', true],
      ['antigravity', true],
      ['agy', true],
      ['claude-sonnet-5-5', false],
      ['opencode-go/deepseek-v4', false],
      ['', false],
      [undefined, false],
      [null, false],
    ])('detects %s -> %s', (id, expected) => {
      expect(isAntigravityModel(id as string | undefined | null)).toBe(expected);
    });
  });

  describe('bucketTone', () => {
    it.each([
      [1, 'good'],
      [0.5, 'good'],
      [0.49, 'warn'],
      [0.2, 'warn'],
      [0.19, 'low'],
      [0, 'low'],
    ])('fraction %s -> %s', (fraction, expected) => {
      expect(bucketTone(fraction)).toBe(expected);
    });
  });

  describe('bucketLabel', () => {
    it.each([
      ['weekly', 'Weekly'],
      ['5h', '5-hour'],
      ['daily', 'daily'],
    ])('window %s -> %s', (window, expected) => {
      expect(bucketLabel(window)).toBe(expected);
    });
  });

  describe('formatResetIn', () => {
    const now = Date.parse('2026-11-16T12:00:00Z');

    it.each([
      [null, null],
      [undefined, null],
      ['', null],
      ['not-a-date', null],
      ['2026-11-16T12:00:00Z', 'now'],
      ['2026-11-16T11:55:00Z', 'now'],
      ['2026-11-16T12:00:30Z', '<1m'],
      ['2026-11-16T12:01:00Z', '1m'],
      ['2026-11-16T12:45:00Z', '45m'],
      ['2026-11-16T13:00:00Z', '1h'],
      ['2026-11-16T13:38:00Z', '1h 38m'],
      ['2026-11-18T12:00:00Z', '2d'],
      ['2026-11-22T05:00:00Z', '5d 17h'],
    ])('formats %s -> %s', (resetTime, expected) => {
      expect(formatResetIn(resetTime, now)).toBe(expected);
    });
  });

  describe('quotaRows', () => {
    it('maps groups and buckets to rows, skipping empty groups', () => {
      const now = Date.parse('2026-11-16T12:00:00Z');
      const rows: QuotaRow[] = quotaRows(
        snap([
          group('Gemini Models', [
            {
              bucketId: 'gemini-weekly',
              displayName: 'Weekly Limit Remaining',
              description: 'You have used some of your weekly limit, it will fully refresh in 5 days, 17 hours.',
              window: 'weekly',
              remainingFraction: 0.6238,
              resetTime: '2026-11-21T12:00:00Z',
            },
            {
              bucketId: 'gemini-5h',
              displayName: 'Five Hour Limit Remaining',
              description: '...refresh in 1 hour, 38 minutes.',
              window: '5h',
              remainingFraction: 0.1962,
              resetTime: '2026-11-16T13:38:00Z',
            },
          ]),
          group('Empty Group', []),
        ]),
        now,
      );
      expect(rows).toHaveLength(2);
      expect(rows[0]).toMatchObject({
        group: 'Gemini Models',
        label: 'Weekly',
        displayName: 'Weekly Limit Remaining',
        fraction: 0.6238,
        percent: '62%',
        tone: 'good',
        resetIn: '5d',
      });
      expect(rows[1]).toMatchObject({
        group: 'Gemini Models',
        label: '5-hour',
        displayName: 'Five Hour Limit Remaining',
        fraction: 0.1962,
        percent: '20%',
        tone: 'low',
        resetIn: '1h 38m',
      });
    });

    it('verbatim description', () => {
      const rows: QuotaRow[] = quotaRows(
        snap([
          group('G', [
            {
              bucketId: 'b',
              displayName: 'Five Hour Limit Remaining',
              description: '...refresh in 1 hour, 38 minutes.',
              window: '5h',
              remainingFraction: 0.5,
              resetTime: '2026-11-15T22:47:13Z',
            },
          ]),
        ]),
      );
      const first = rows[0];
      expect(first).toBeDefined();
      expect(first?.description).toBe('...refresh in 1 hour, 38 minutes.');
    });

    it('returns [] when there are no groups', () => {
      expect(quotaRows(snap([]))).toEqual([]);
    });
  });
});
