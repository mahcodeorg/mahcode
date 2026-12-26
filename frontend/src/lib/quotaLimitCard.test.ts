import { describe, expect, it } from 'vitest';
import type { QuotaBlockInfo } from '../api/types';
import {
  QUOTA_LIMIT_MARKER,
  formatQuotaBadgeLabel,
  formatQuotaBotStatus,
  formatQuotaCountdown,
  formatQuotaLocalTime,
  parseQuotaLimitCard,
} from './quotaLimitCard';

const sampleInfo: QuotaBlockInfo = {
  provider: 'claude',
  provider_label: 'Claude',
  group_label: null,
  window_label: '5h',
  resets_at: '2026-12-26T17:20:00Z',
  resume_at: '2026-12-26T17:25:00Z',
  raw_message: 'You have hit your 5-hour usage limit.',
  hit_at: '2026-12-26T15:00:00Z',
  auto_resume_scheduled: true,
  auto_resume_at: '2026-12-26T17:25:00Z',
};

describe('parseQuotaLimitCard', () => {
  it('parses a valid quota-limit marker payload', () => {
    const raw = `${QUOTA_LIMIT_MARKER}\n${JSON.stringify(sampleInfo)}`;
    expect(parseQuotaLimitCard(raw)).toEqual(sampleInfo);
  });

  it('returns null for normal text, missing newline, or malformed JSON', () => {
    expect(parseQuotaLimitCard('Hello world')).toBeNull();
    expect(parseQuotaLimitCard(`${QUOTA_LIMIT_MARKER} ${JSON.stringify(sampleInfo)}`)).toBeNull();
    expect(parseQuotaLimitCard(`${QUOTA_LIMIT_MARKER}\n{not json`)).toBeNull();
    expect(parseQuotaLimitCard(`${QUOTA_LIMIT_MARKER}\n[]`)).toBeNull();
    expect(parseQuotaLimitCard(`${QUOTA_LIMIT_MARKER}\n{"provider":"claude"}`)).toBeNull();
  });
});

describe('formatQuotaBadgeLabel', () => {
  it('formats single-group and multi-group badges', () => {
    expect(formatQuotaBadgeLabel(sampleInfo)).toBe('Quota limit · Claude 5h');
    expect(
      formatQuotaBadgeLabel({
        ...sampleInfo,
        provider: 'antigravity',
        provider_label: 'Antigravity',
        group_label: 'Gemini',
        window_label: '5h',
      }),
    ).toBe('Antigravity · Gemini 5h');
    expect(
      formatQuotaBadgeLabel({
        ...sampleInfo,
        provider: 'codex',
        provider_label: 'Codex',
        window_label: null,
      }),
    ).toBe('Quota limit · Codex');
  });
});

describe('formatQuotaLocalTime & formatQuotaCountdown', () => {
  it('formats same-day and next-day local times', () => {
    const now = new Date(2026, 11, 26, 14, 0, 0);
    const sameDay = new Date(2026, 11, 26, 17, 20, 0);
    const nextDay = new Date(2026, 11, 27, 9, 15, 0);

    const sameText = formatQuotaLocalTime(sameDay.toISOString(), now.getTime());
    expect(sameText).toBeTruthy();
    expect(sameText).not.toContain('Tomorrow');

    const nextText = formatQuotaLocalTime(nextDay.toISOString(), now.getTime());
    expect(nextText).toMatch(/^Tomorrow, /);

    expect(formatQuotaLocalTime(null, now.getTime())).toBeNull();
    expect(formatQuotaLocalTime('not-a-date', now.getTime())).toBeNull();
  });

  it('formats relative countdowns', () => {
    const nowMs = Date.parse('2026-12-26T16:08:00Z');
    expect(formatQuotaCountdown('2026-12-26T17:20:00Z', nowMs)).toBe('in 1h 12m');
    expect(formatQuotaCountdown('2026-12-26T16:53:00Z', nowMs)).toBe('in 45m');
    expect(formatQuotaCountdown('2026-12-26T16:08:20Z', nowMs)).toBe('in <1m');
    expect(formatQuotaCountdown('2026-12-26T16:00:00Z', nowMs)).toBe('now');
    expect(formatQuotaCountdown(null, nowMs)).toBeNull();
  });
});

describe('formatQuotaBotStatus', () => {
  it('includes formatted time when known and falls back to Quota limit', () => {
    const now = new Date(2026, 11, 26, 14, 0, 0);
    const reset = new Date(2026, 11, 26, 17, 20, 0);
    expect(formatQuotaBotStatus({ resets_at: reset.toISOString(), resume_at: null }, now.getTime())).toMatch(/^Quota · /);
    expect(formatQuotaBotStatus({ resets_at: null, resume_at: null }, now.getTime())).toBe('Quota limit');
  });
});
