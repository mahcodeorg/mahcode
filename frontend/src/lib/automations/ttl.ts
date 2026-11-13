// Auto-delete TTL for sessions created by automation runs.

export const TTL_MIN_SECONDS = 300;
export const TTL_MAX_SECONDS = 90 * 86_400;

export type TtlUnit = 'minutes' | 'hours' | 'days';

export const TTL_UNIT_SECONDS: Record<TtlUnit, number> = { minutes: 60, hours: 3600, days: 86_400 };

export const TTL_PRESETS: { label: string; seconds: number }[] = [
  { label: '1 hour', seconds: 3600 },
  { label: '6 hours', seconds: 6 * 3600 },
  { label: '1 day', seconds: 86_400 },
  { label: '7 days', seconds: 7 * 86_400 },
  { label: '30 days', seconds: 30 * 86_400 },
];

export const DEFAULT_TTL_SECONDS = 7 * 86_400;

export function isTtlPreset(seconds: number | null | undefined): boolean {
  return TTL_PRESETS.some((preset) => preset.seconds === seconds);
}

/** Validation message, or null when `seconds` is an allowed TTL. */
export function validateTtl(seconds: number | null | undefined): string | null {
  if (seconds === null || seconds === undefined || !Number.isFinite(seconds)) return 'Enter a duration';
  if (!Number.isInteger(seconds)) return 'Use whole minutes';
  if (seconds < TTL_MIN_SECONDS) return 'The shortest auto-delete delay is 5 minutes';
  if (seconds > TTL_MAX_SECONDS) return 'The longest auto-delete delay is 90 days';
  return null;
}

/** Largest unit that expresses `seconds` exactly (for the custom input). */
export function ttlToParts(seconds: number): { value: number; unit: TtlUnit } {
  if (seconds % 86_400 === 0) return { value: seconds / 86_400, unit: 'days' };
  if (seconds % 3600 === 0) return { value: seconds / 3600, unit: 'hours' };
  return { value: Math.round(seconds / 60), unit: 'minutes' };
}

export function partsToTtl(value: number, unit: TtlUnit): number {
  return Math.round(value * TTL_UNIT_SECONDS[unit]);
}

/** "1 hour", "6 hours", "90 minutes", "7 days". */
export function formatTtl(seconds: number): string {
  const { value, unit } = ttlToParts(seconds);
  const singular = unit.slice(0, -1);
  return `${value} ${value === 1 ? singular : unit}`;
}
