import { useState, type PointerEvent } from 'react';
import type { UsageMode } from '../../api/usage';
import { displayFraction, formatPercent } from './usageModel';
import {
  formatAxisDate,
  formatTooltipTime,
  nearestPointIndex,
  type ChartPoint,
} from './usageHistoryModel';

export const CHART_SVG_WIDTH = 520;
export const CHART_SVG_HEIGHT = 220;
export const CHART_PAD_LEFT = 40;
export const CHART_PAD_RIGHT = 14;
export const CHART_PAD_TOP = 16;
export const CHART_PAD_BOTTOM = 28;
export const CHART_PLOT_W = CHART_SVG_WIDTH - CHART_PAD_LEFT - CHART_PAD_RIGHT;
export const CHART_PLOT_H = CHART_SVG_HEIGHT - CHART_PAD_TOP - CHART_PAD_BOTTOM;

export interface UsageHistoryChartProps {
  points: readonly ChartPoint[];
  d: string;
  areaD: string;
  mode: UsageMode;
  fromMs: number;
  toMs: number;
  ariaLabel: string;
  timeZone?: string;
}

export function UsageHistoryChart({
  points,
  d,
  areaD,
  mode,
  fromMs,
  toMs,
  ariaLabel,
  timeZone,
}: UsageHistoryChartProps) {
  const [hoverIndex, setHoverIndex] = useState<number | null>(null);

  const gridFractions = [0, 0.5, 1];
  const warnY = (1 - displayFraction(0.8, mode)) * CHART_PLOT_H;
  const dangerY = (1 - displayFraction(0.95, mode)) * CHART_PLOT_H;
  const midMs = Math.round((fromMs + toMs) / 2);
  const lastPoint = points.length > 0 ? points[points.length - 1]! : null;
  const hovered = hoverIndex !== null ? (points[hoverIndex] ?? null) : null;

  const handlePointerMove = (e: PointerEvent<SVGSVGElement>) => {
    const rect = e.currentTarget.getBoundingClientRect();
    if (rect.width <= 0) return;
    const svgX = ((e.clientX - rect.left) / rect.width) * CHART_SVG_WIDTH;
    const plotX = svgX - CHART_PAD_LEFT;
    setHoverIndex(nearestPointIndex(points, plotX));
  };

  return (
    <div className="relative">
      <svg
        role="img"
        aria-label={ariaLabel}
        viewBox={`0 0 ${CHART_SVG_WIDTH} ${CHART_SVG_HEIGHT}`}
        onPointerMove={handlePointerMove}
        onPointerLeave={() => setHoverIndex(null)}
        className="h-56 w-full select-none overflow-visible"
      >
        <g transform={`translate(${CHART_PAD_LEFT}, ${CHART_PAD_TOP})`}>
          {gridFractions.map((frac) => {
            const y = (1 - frac) * CHART_PLOT_H;
            return (
              <g key={frac}>
                <line
                  x1={0}
                  y1={y}
                  x2={CHART_PLOT_W}
                  y2={y}
                  stroke="currentColor"
                  strokeOpacity={0.25}
                  strokeWidth={1}
                  className="text-border"
                />
                <text
                  x={-8}
                  y={y + 3}
                  textAnchor="end"
                  fill="currentColor"
                  className="text-[10px] tabular-nums text-muted"
                >
                  {Math.round(frac * 100)}%
                </text>
              </g>
            );
          })}

          <line
            x1={0}
            y1={warnY}
            x2={CHART_PLOT_W}
            y2={warnY}
            stroke="currentColor"
            strokeDasharray="4 4"
            strokeOpacity={0.65}
            strokeWidth={1}
            className="text-warn"
          />
          <line
            x1={0}
            y1={dangerY}
            x2={CHART_PLOT_W}
            y2={dangerY}
            stroke="currentColor"
            strokeDasharray="4 4"
            strokeOpacity={0.75}
            strokeWidth={1}
            className="text-danger"
          />

          {areaD && (
            <path
              d={areaD}
              fill="currentColor"
              fillOpacity={0.14}
              className="text-accent"
            />
          )}

          {d && (
            <path
              d={d}
              fill="none"
              stroke="currentColor"
              strokeWidth={2}
              strokeLinecap="round"
              strokeLinejoin="round"
              className="text-accent"
            />
          )}

          {hovered && (
            <line
              x1={hovered.x}
              y1={0}
              x2={hovered.x}
              y2={CHART_PLOT_H}
              stroke="currentColor"
              strokeOpacity={0.35}
              strokeDasharray="2 2"
              strokeWidth={1}
              className="text-fg"
            />
          )}

          {lastPoint && (
            <circle
              cx={lastPoint.x}
              cy={lastPoint.y}
              r={3.5}
              fill="currentColor"
              className="text-accent"
            />
          )}

          {hovered && (
            <circle
              cx={hovered.x}
              cy={hovered.y}
              r={4.5}
              fill="currentColor"
              stroke="currentColor"
              strokeWidth={2}
              className="text-accent"
            />
          )}

          {[
            { ms: fromMs, x: 0, anchor: 'start' as const },
            { ms: midMs, x: CHART_PLOT_W / 2, anchor: 'middle' as const },
            { ms: toMs, x: CHART_PLOT_W, anchor: 'end' as const },
          ].map((tick) => (
            <text
              key={tick.anchor}
              x={tick.x}
              y={CHART_PLOT_H + 18}
              textAnchor={tick.anchor}
              fill="currentColor"
              className="text-[10px] text-muted"
            >
              {formatAxisDate(tick.ms, timeZone)}
            </text>
          ))}
        </g>
      </svg>

      {hovered && (
        <div
          role="tooltip"
          style={{
            left: `${((CHART_PAD_LEFT + hovered.x) / CHART_SVG_WIDTH) * 100}%`,
            top: `${Math.max(4, ((CHART_PAD_TOP + hovered.y) / CHART_SVG_HEIGHT) * 100 - 16)}%`,
          }}
          className="pointer-events-none absolute -translate-x-1/2 rounded-md border border-border bg-surface px-2 py-1 text-[11px] shadow-md"
        >
          <div className="font-medium tabular-nums text-fg">
            {formatPercent(hovered.displayFraction)} {mode === 'left' ? 'left' : 'used'}
          </div>
          <div className="whitespace-nowrap text-[10px] text-muted">
            {formatTooltipTime(hovered.tMs, timeZone)}
          </div>
        </div>
      )}
    </div>
  );
}
