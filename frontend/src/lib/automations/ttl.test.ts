import { describe, expect, it } from 'vitest';
import { formatTtl, isTtlPreset, partsToTtl, TTL_PRESETS, ttlToParts, validateTtl } from './ttl';

describe('TTL', () => {
  it('offers the documented presets', () => {
    expect(TTL_PRESETS.map((p) => p.label)).toEqual(['1 hour', '6 hours', '1 day', '7 days', '30 days']);
    expect(isTtlPreset(86_400)).toBe(true);
    expect(isTtlPreset(5400)).toBe(false);
  });

  it('validates 5 minutes to 90 days', () => {
    expect(validateTtl(300)).toBeNull();
    expect(validateTtl(90 * 86_400)).toBeNull();
    expect(validateTtl(299)).toMatch(/5 minutes/);
    expect(validateTtl(90 * 86_400 + 1)).toMatch(/90 days/);
    expect(validateTtl(Number.NaN)).toBe('Enter a duration');
    expect(validateTtl(null)).toBe('Enter a duration');
    expect(validateTtl(300.5)).toBe('Use whole minutes');
  });

  it('splits into the largest exact unit and formats', () => {
    expect(ttlToParts(5400)).toEqual({ value: 90, unit: 'minutes' });
    expect(ttlToParts(7200)).toEqual({ value: 2, unit: 'hours' });
    expect(ttlToParts(14 * 86_400)).toEqual({ value: 14, unit: 'days' });
    expect(partsToTtl(90, 'minutes')).toBe(5400);
    expect(formatTtl(3600)).toBe('1 hour');
    expect(formatTtl(6 * 3600)).toBe('6 hours');
    expect(formatTtl(86_400)).toBe('1 day');
    expect(formatTtl(300)).toBe('5 minutes');
  });
});
