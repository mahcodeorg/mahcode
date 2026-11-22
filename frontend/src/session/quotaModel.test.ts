import { describe, expect, it } from 'vitest';
import type { AntigravityGroup } from '../api/types';
import {
  bucketLabel,
  bucketTone,
  formatResetIn,
  isAntigravityModel,
  isClaudeCodeModel,
  quotaProvider,
  quotaRows,
  type QuotaRow,
} from './quotaModel';

const group = (name: string, buckets: any[]): AntigravityGroup => ({ displayName: name, buckets });

const snap = (groups: AntigravityGroup[]): { groups: AntigravityGroup[] } => ({ groups });

describe('quotaModel', () => {
  describe('isClaudeCodeModel / quotaProvider', () => {
    it.each([
      ['claude-code/opus', true],
      ['claude-cli/sonnet', true],
      ['Claude-Code/default', true],
      ['claude-sonnet-5-5', false],
      ['anthropic/claude-opus-5-5', false],
      [null, false],
    ])('isClaudeCodeModel(%s) = %s', (id, expected) => {
      expect(isClaudeCodeModel(id as string | null)).toBe(expected);
    });

    it('maps models to the right quota provider', () => {
      expect(quotaProvider('antigravity/gemini-3.8-flash-high')).toBe('antigravity');
      expect(quotaProvider('claude-code/opus')).toBe('claude');
      expect(quotaProvider('opencode-go/glm-5.3-flash')).toBe('opencode');
      expect(quotaProvider('opencode-go')).toBe('opencode');
      expect(quotaProvider('opencode-go/glm-5.3-flash#high')).toBe('opencode');
      expect(quotaProvider('opencode/glm-5.3-flash')).toBeNull();
      expect(quotaProvider('openai/gpt-5')).toBeNull();
      expect(quotaProvider(undefined)).toBeNull();
    });
  });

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
      [0, 'good'],
      [0.59, 'good'],
      [0.6, 'warn'],
      [0.84, 'warn'],
      [0.85, 'low'],
      [1, 'low'],
    ])('usedFraction %s -> %s', (usedFraction, expected) => {
      expect(bucketTone(usedFraction)).toBe(expected);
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
    it('maps groups and buckets to used-percentage rows, skipping empty groups', () => {
      const now = Date.parse('2026-11-16T12:00:00Z');
      const rows: QuotaRow[] = quotaRows(
        snap([
          group('Gemini Models', [
            {
              bucketId: 'gemini-weekly',
              displayName: 'Weekly Limit Remaining',
              description: 'You have used some of your weekly limit, it will fully refresh in 5 days, 17 hours.',
              window: 'weekly',
              remainingFraction: 0.94,
              resetTime: '2026-11-21T12:00:00Z',
            },
            {
              bucketId: 'gemini-5h',
              displayName: 'Five Hour Limit Remaining',
              description: '...refresh in 1 hour, 38 minutes.',
              window: '5h',
              remainingFraction: 0.35,
              resetTime: '2026-11-16T13:38:00Z',
            },
            {
              bucketId: 'gemini-daily',
              displayName: 'Daily Limit Remaining',
              description: '...refresh in 45 minutes.',
              window: 'daily',
              remainingFraction: 0.1,
              resetTime: '2026-11-16T12:45:00Z',
            },
          ]),
          group('Empty Group', []),
        ]),
        now,
      );
      expect(rows).toHaveLength(3);
      expect(rows[0]).toMatchObject({
        group: 'Gemini Models',
        label: 'Weekly',
        displayName: 'Weekly Limit Remaining',
        percent: '6% used',
        tone: 'good',
        resetIn: '5d',
      });
      expect(rows[0]?.fraction).toBeCloseTo(0.06, 5);
      expect(rows[1]).toMatchObject({
        group: 'Gemini Models',
        label: '5-hour',
        displayName: 'Five Hour Limit Remaining',
        percent: '65% used',
        tone: 'warn',
        resetIn: '1h 38m',
      });
      expect(rows[1]?.fraction).toBeCloseTo(0.65, 5);
      expect(rows[2]).toMatchObject({
        group: 'Gemini Models',
        label: 'daily',
        displayName: 'Daily Limit Remaining',
        percent: '90% used',
        tone: 'low',
        resetIn: '45m',
      });
      expect(rows[2]?.fraction).toBeCloseTo(0.9, 5);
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

describe('codex quota provider', () => {
  it('maps codex / codex-cli model ids to the codex meter', async () => {
    const { quotaProvider, isCodexModel } = await import('./quotaModel');
    expect(quotaProvider('codex/gpt-5.5#xhigh')).toBe('codex');
    expect(quotaProvider('codex-cli/gpt-5.5')).toBe('codex');
    expect(isCodexModel('openai/gpt-5.5')).toBe(false);
    expect(isCodexModel(null)).toBe(false);
  });
});
