// Day-of-week sets <-> the cron day-of-week field (0 = Sunday … 6 = Saturday).

export const ALL_DAYS = [0, 1, 2, 3, 4, 5, 6] as const;
/** Chip order in the UI: Monday first. */
export const DAY_ORDER = [1, 2, 3, 4, 5, 6, 0] as const;
export const DAY_SHORT = ['Sun', 'Mon', 'Tue', 'Wed', 'Thu', 'Fri', 'Sat'] as const;
export const DAY_LONG = ['Sunday', 'Monday', 'Tuesday', 'Wednesday', 'Thursday', 'Friday', 'Saturday'] as const;

export type DayPreset = 'weekdays' | 'every' | 'weekends';

export const DAY_PRESETS: Record<DayPreset, number[]> = {
  weekdays: [1, 2, 3, 4, 5],
  every: [0, 1, 2, 3, 4, 5, 6],
  weekends: [0, 6],
};

export function normalizeDays(days: readonly number[]): number[] {
  return [...new Set(days.map((d) => ((d % 7) + 7) % 7))].sort((a, b) => a - b);
}

export function sameDays(a: readonly number[], b: readonly number[]): boolean {
  const x = normalizeDays(a);
  const y = normalizeDays(b);
  return x.length === y.length && x.every((d, i) => d === y[i]);
}

export function isAllDays(days: readonly number[]): boolean {
  return normalizeDays(days).length === 7;
}

/** Cron day-of-week field: `*`, ranges for runs of 3+ days, else a list. */
export function daysToCron(days: readonly number[]): string {
  const sorted = normalizeDays(days);
  if (sorted.length === 7) return '*';
  const parts: string[] = [];
  let i = 0;
  while (i < sorted.length) {
    let j = i;
    while (j + 1 < sorted.length && sorted[j + 1] === sorted[j]! + 1) j++;
    if (j - i >= 2) parts.push(`${sorted[i]}-${sorted[j]}`);
    else for (let k = i; k <= j; k++) parts.push(String(sorted[k]));
    i = j + 1;
  }
  return parts.join(',');
}

/** Parses a numeric cron day-of-week field; null for anything else (names, steps, `?`). */
export function cronToDays(field: string): number[] | null {
  if (field === '*') return [...ALL_DAYS];
  const days: number[] = [];
  for (const token of field.split(',')) {
    const range = /^(\d)(?:-(\d))?$/.exec(token);
    if (!range) return null;
    const from = Number(range[1]);
    const to = range[2] === undefined ? from : Number(range[2]);
    if (from > 7 || to > 7 || to < from) return null;
    for (let d = from; d <= to; d++) days.push(d % 7);
  }
  return days.length ? normalizeDays(days) : null;
}

/** "Weekdays", "Every day", "Weekends", or "Mon, Wed, Fri". */
export function describeDays(days: readonly number[]): string {
  const sorted = normalizeDays(days);
  if (sorted.length === 7) return 'Every day';
  if (sameDays(sorted, DAY_PRESETS.weekdays)) return 'Weekdays';
  if (sameDays(sorted, DAY_PRESETS.weekends)) return 'Weekends';
  return DAY_ORDER.filter((d) => sorted.includes(d))
    .map((d) => DAY_SHORT[d])
    .join(', ');
}
