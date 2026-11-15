import { describe, expect, it } from 'vitest';
import type { AntigravityGroup } from '../api/types';
import {
  bucketLabel,
  bucketTone,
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

  describe('quotaRows', () => {
    it('maps groups and buckets to rows, skipping empty groups', () => {
      const rows: QuotaRow[] = quotaRows(
        snap([
          group('Gemini Models', [
            {
              bucketId: 'gemini-weekly',
              displayName: 'Weekly Limit Remaining',
              description: 'You have used some of your weekly limit, it will fully refresh in 5 days, 17 hours.',
              window: 'weekly',
              remainingFraction: 0.6238,
              resetTime: new Date(Date.now() + 5 * 24 * 60 * 60_000).toISOString(),
            },
            {
              bucketId: 'gemini-5h',
              displayName: 'Five Hour Limit Remaining',
              description: '...refresh in 1 hour, 38 minutes.',
              window: '5h',
              remainingFraction: 0.1962,
              resetTime: new Date(Date.now() + 98 * 60_000).toISOString(),
            },
          ]),
          group('Empty Group', []),
        ]),
      );
      expect(rows).toHaveLength(2);
      expect(rows[0]).toMatchObject({
        group: 'Gemini Models',
        label: 'Weekly',
        displayName: 'Weekly Limit Remaining',
        fraction: 0.6238,
        percent: '62%',
        tone: 'good',
      });
      expect(rows[1]).toMatchObject({
        group: 'Gemini Models',
        label: '5-hour',
        displayName: 'Five Hour Limit Remaining',
        fraction: 0.1962,
        percent: '20%',
        tone: 'low',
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
