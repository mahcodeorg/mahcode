import type { UsageHistoryPoint, UsageMode } from '../../api/usage';
import { displayFraction } from './usageModel';

const DAY_MS = 24 * 60 * 60 * 1000;
export const HISTORY_GAP_MS = 6 * 60 * 60 * 1000;

export interface ChartPoint {
  x: number;
  y: number;
  t: string;
  tMs: number;
  usedFraction: number;
  displayFraction: number;
}

export interface ChartPathOptions {
  width: number;
  height: number;
  mode: UsageMode;
  fromMs: number;
  toMs: number;
  paddingX?: number;
  paddingY?: number;
}

export interface ChartPathResult {
  d: string;
  areaD: string;
  points: ChartPoint[];
}

export interface UsageHistorySummary {
  latest: number | null;
  peak: number | null;
  average: number | null;
  count: number;
}

interface ParsedPoint {
  point: UsageHistoryPoint;
  tMs: number;
  usedFraction: number;
}

function clamp01(value: number): number {
  if (!Number.isFinite(value)) return 0;
  return Math.min(1, Math.max(0, value));
}

function fmtCoord(value: number): string {
  return Number(value.toFixed(2)).toString();
}

function parseAndSortPoints(points: readonly UsageHistoryPoint[]): ParsedPoint[] {
  const parsed: ParsedPoint[] = [];
  for (const point of points) {
    const tMs = Date.parse(point.t);
    if (Number.isNaN(tMs)) continue;
    parsed.push({
      point,
      tMs,
      usedFraction: clamp01(point.used_fraction),
    });
  }
  parsed.sort((a, b) => a.tMs - b.tMs);
  return parsed;
}

/**
 * Filter history points to the trailing `days` window ending at `nowMs`,
 * returning them sorted ascending by timestamp `t`.
 */
export function filterRange(
  points: readonly UsageHistoryPoint[],
  days: 7 | 30 | number,
  nowMs = Date.now(),
): UsageHistoryPoint[] {
  const cutoffMs = nowMs - days * DAY_MS;
  return parseAndSortPoints(points)
    .filter((item) => item.tMs >= cutoffMs && item.tMs <= nowMs)
    .map((item) => item.point);
}

/**
 * Convert history points into an SVG line path `d`, area fill path `areaD`,
 * and per-point coordinates. Gaps larger than 6 hours split the line into
 * separate `M` segments.
 */
export function toChartPath(
  points: readonly UsageHistoryPoint[],
  options: ChartPathOptions,
): ChartPathResult {
  const { width, height, mode, fromMs, toMs, paddingX = 0, paddingY = 0 } = options;
  const sorted = parseAndSortPoints(points);
  if (sorted.length === 0 || width <= 0 || height <= 0) {
    return { d: '', areaD: '', points: [] };
  }

  const innerW = Math.max(0, width - paddingX * 2);
  const innerH = Math.max(0, height - paddingY * 2);
  const span = toMs - fromMs;

  const chartPoints: ChartPoint[] = sorted.map((item) => {
    const xRatio = span > 0 ? clamp01((item.tMs - fromMs) / span) : 0.5;
    const shown = displayFraction(item.usedFraction, mode);
    return {
      x: paddingX + xRatio * innerW,
      y: paddingY + (1 - shown) * innerH,
      t: item.point.t,
      tMs: item.tMs,
      usedFraction: item.usedFraction,
      displayFraction: shown,
    };
  });

  const lineParts: string[] = [];
  const segments: ChartPoint[][] = [];

  for (let i = 0; i < chartPoints.length; i += 1) {
    const pt = chartPoints[i]!;
    const prev = i > 0 ? chartPoints[i - 1]! : null;
    const isBreak = prev === null || pt.tMs - prev.tMs > HISTORY_GAP_MS;
    if (isBreak) {
      lineParts.push(`M ${fmtCoord(pt.x)} ${fmtCoord(pt.y)}`);
      segments.push([pt]);
    } else {
      lineParts.push(`L ${fmtCoord(pt.x)} ${fmtCoord(pt.y)}`);
      segments[segments.length - 1]!.push(pt);
    }
  }

  const baselineY = paddingY + innerH;
  const areaParts: string[] = [];
  for (const seg of segments) {
    if (seg.length < 2) continue;
    const first = seg[0]!;
    const last = seg[seg.length - 1]!;
    const segMoves = seg.map((p) => `L ${fmtCoord(p.x)} ${fmtCoord(p.y)}`).join(' ');
    areaParts.push(
      `M ${fmtCoord(first.x)} ${fmtCoord(baselineY)} ${segMoves} L ${fmtCoord(last.x)} ${fmtCoord(baselineY)} Z`,
    );
  }

  return {
    d: lineParts.join(' '),
    areaD: areaParts.join(' '),
    points: chartPoints,
  };
}

/**
 * Compute latest, peak, and average *used* fractions for a series of points.
 * Returns `null` metrics when `points` has no valid samples.
 */
export function historySummary(points: readonly UsageHistoryPoint[]): UsageHistorySummary {
  const sorted = parseAndSortPoints(points);
  if (sorted.length === 0) {
    return { latest: null, peak: null, average: null, count: 0 };
  }

  let peak = 0;
  let sum = 0;
  for (const item of sorted) {
    if (item.usedFraction > peak) peak = item.usedFraction;
    sum += item.usedFraction;
  }

  return {
    latest: sorted[sorted.length - 1]!.usedFraction,
    peak,
    average: sum / sorted.length,
    count: sorted.length,
  };
}

/** Find the index of the chart point nearest to `x`, or `null` if empty. */
export function nearestPointIndex(points: readonly ChartPoint[], x: number): number | null {
  if (points.length === 0) return null;
  let bestIdx = 0;
  let bestDist = Math.abs(points[0]!.x - x);
  for (let i = 1; i < points.length; i += 1) {
    const dist = Math.abs(points[i]!.x - x);
    if (dist < bestDist) {
      bestDist = dist;
      bestIdx = i;
    }
  }
  return bestIdx;
}

const DEFAULT_DATE_FMT = new Intl.DateTimeFormat('en-US', {
  month: 'short',
  day: 'numeric',
});

const DEFAULT_TIME_FMT = new Intl.DateTimeFormat('en-US', {
  month: 'short',
  day: 'numeric',
  hour: '2-digit',
  minute: '2-digit',
  hour12: false,
});

/** Format an epoch timestamp as a short axis date label (e.g. `"Dec 16"`). */
export function formatAxisDate(ms: number, timeZone?: string): string {
  const fmt = timeZone
    ? new Intl.DateTimeFormat('en-US', { month: 'short', day: 'numeric', timeZone })
    : DEFAULT_DATE_FMT;
  return fmt.format(new Date(ms));
}

/** Format an epoch timestamp for the chart hover tooltip. */
export function formatTooltipTime(ms: number, timeZone?: string): string {
  const fmt = timeZone
    ? new Intl.DateTimeFormat('en-US', {
        month: 'short',
        day: 'numeric',
        hour: '2-digit',
        minute: '2-digit',
        hour12: false,
        timeZone,
      })
    : DEFAULT_TIME_FMT;
  return fmt.format(new Date(ms));
}
