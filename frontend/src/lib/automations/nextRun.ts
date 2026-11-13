// Compact run-time labels: "in 25 min · Fri 09:00".

import { formatDuration } from '../format';

const DAY_MS = 86_400_000;

function clock(date: Date, timeZone?: string): string {
  return new Intl.DateTimeFormat('en-GB', { hour: '2-digit', minute: '2-digit', hourCycle: 'h23', timeZone }).format(date);
}

function weekday(date: Date, timeZone?: string): string {
  return new Intl.DateTimeFormat('en-US', { weekday: 'short', timeZone }).format(date);
}

function monthDay(date: Date, timeZone?: string): string {
  return new Intl.DateTimeFormat('en-US', { month: 'short', day: 'numeric', timeZone }).format(date);
}

function dayKey(date: Date, timeZone?: string): string {
  return new Intl.DateTimeFormat('en-CA', { year: 'numeric', month: '2-digit', day: '2-digit', timeZone }).format(date);
}

/** "in 25 min", "in 3 h 10 min", "in 2 days", "now", or "5 min ago". */
export function relativeUntil(iso: string, now = Date.now()): string {
  const diff = Date.parse(iso) - now;
  if (Number.isNaN(diff)) return '';
  const abs = Math.abs(diff);
  const minutes = Math.round(abs / 60_000);
  let span: string;
  if (minutes < 1) return 'now';
  if (minutes < 60) span = `${minutes} min`;
  else if (minutes < 24 * 60) {
    const h = Math.floor(minutes / 60);
    const m = minutes % 60;
    span = m ? `${h} h ${m} min` : `${h} h`;
  } else {
    const days = Math.round(abs / DAY_MS);
    span = `${days} day${days === 1 ? '' : 's'}`;
  }
  return diff > 0 ? `in ${span}` : `${span} ago`;
}

/** Absolute label: "09:00" today, "Tomorrow 09:00", "Fri 09:00" this week, else "Nov 20 09:00". */
export function absoluteRunTime(iso: string, now = Date.now(), timeZone?: string): string {
  const date = new Date(iso);
  if (Number.isNaN(date.getTime())) return '';
  const time = clock(date, timeZone);
  const today = dayKey(new Date(now), timeZone);
  const key = dayKey(date, timeZone);
  if (key === today) return `Today ${time}`;
  if (key === dayKey(new Date(now + DAY_MS), timeZone)) return `Tomorrow ${time}`;
  const diff = date.getTime() - now;
  if (diff > 0 && diff < 6 * DAY_MS) return `${weekday(date, timeZone)} ${time}`;
  return `${monthDay(date, timeZone)} ${time}`;
}

/** List label for the next run: "in 25 min · Fri 09:00". */
export function formatNextRun(iso: string | null | undefined, now = Date.now(), timeZone?: string): string {
  if (!iso) return 'Not scheduled';
  const relative = relativeUntil(iso, now);
  const absolute = absoluteRunTime(iso, now, timeZone);
  if (!relative || !absolute) return '';
  return `${relative} · ${absolute}`;
}

/** Full date-time for previews: "Fri, Nov 14, 09:00". */
export function formatRunDateTime(iso: string, timeZone?: string): string {
  const date = new Date(iso);
  if (Number.isNaN(date.getTime())) return iso;
  const day = new Intl.DateTimeFormat('en-US', { weekday: 'short', month: 'short', day: 'numeric', timeZone }).format(date);
  return `${day}, ${clock(date, timeZone)}`;
}

/** "42s", "3m 05s", "1h 02m"; empty while unfinished. */
export function runDuration(startedAt: string, finishedAt: string | null): string {
  if (!finishedAt) return '';
  const ms = Date.parse(finishedAt) - Date.parse(startedAt);
  return ms >= 0 ? formatDuration(ms) : '';
}
