import { useLayoutEffect, useRef, useState, type RefObject } from 'react';
import { createPortal } from 'react-dom';
import { GaugeBar } from './SessionCardGauge';
import type { SessionDetail } from './sessionCardStats';
import { GAUGE_TEXT, middleTruncate, modelFamily, statusPillClass } from './sessionCardStyle';
import { shortModelName } from './sessionCardStats';

const WIDTH = 312;
const GAP = 8;
const MARGIN = 8;
const DIR_MAX_CHARS = 30;

export interface PanelPosition {
  left: number;
  top: number;
}

/** Tallest the panel may be: the viewport minus a margin on each side. */
export function detailMaxHeight(viewport: { height: number }): number {
  return Math.max(0, viewport.height - MARGIN * 2);
}

/**
 * Place the panel right of the anchor, top-aligned, shifted up so its bottom
 * stays inside the viewport (flips left if needed). A panel taller than the
 * viewport starts at the top margin and scrolls internally (`detailMaxHeight`).
 */
export function placeDetailPanel(
  anchor: { top: number; left: number; right: number },
  panel: { width: number; height: number },
  viewport: { width: number; height: number },
): PanelPosition {
  let left = anchor.right + GAP;
  if (left + panel.width > viewport.width - MARGIN) {
    left = Math.max(MARGIN, anchor.left - GAP - panel.width);
  }
  const height = Math.min(panel.height, detailMaxHeight(viewport));
  const top = Math.min(Math.max(MARGIN, anchor.top), Math.max(MARGIN, viewport.height - height - MARGIN));
  return { left, top };
}

/**
 * Floating detail card beside a sidebar row, overlaying the main area. It is
 * non-interactive (pointer-events none) so it never steals hover or focus.
 */
export function SessionDetailPopover({ anchorRef, detail }: { anchorRef: RefObject<HTMLElement>; detail: SessionDetail }) {
  const panelRef = useRef<HTMLDivElement>(null);
  const [pos, setPos] = useState<PanelPosition | null>(null);

  useLayoutEffect(() => {
    const anchor = anchorRef.current;
    const panel = panelRef.current;
    if (!anchor || !panel) return;
    const rect = anchor.getBoundingClientRect();
    setPos(
      placeDetailPanel(
        rect,
        { width: panel.offsetWidth, height: panel.offsetHeight },
        { width: window.innerWidth, height: window.innerHeight },
      ),
    );
  }, [anchorRef, detail]);

  const { gauge } = detail;
  const model = shortModelName(detail.model);
  return createPortal(
    <div
      ref={panelRef}
      role="tooltip"
      data-testid="session-detail-panel"
      style={{
        position: 'fixed',
        width: WIDTH,
        maxWidth: 'calc(100vw - 16px)',
        maxHeight: 'calc(100vh - 16px)',
        left: pos?.left ?? 0,
        top: pos?.top ?? 0,
        visibility: pos ? 'visible' : 'hidden',
      }}
      className="pointer-events-none z-50 overflow-y-auto rounded-xl border border-border bg-raised p-3.5 text-[12px] text-fg shadow-[0_12px_32px_-8px_rgb(0_0_0/0.35)]"
    >
      <div className="truncate text-[13px] font-medium">{detail.title}</div>
      <div className="mt-1.5 flex min-w-0 items-center gap-1.5">
        <span
          data-testid="session-detail-status"
          className={`shrink-0 rounded-full px-2 py-px text-[11px] font-medium ${statusPillClass(detail.status)}`}
        >
          {detail.statusLabel}
        </span>
        {model ? (
          <span
            className="model-chip min-w-0 truncate rounded-full px-2 py-px text-[11px] font-medium"
            data-family={modelFamily(detail.model)}
            title={detail.model ?? undefined}
          >
            {model}
          </span>
        ) : null}
      </div>
      <div className="mt-3">
        <div className="mb-1.5 flex items-center justify-between text-[11px] text-muted">
          <span>Context</span>
          <span className={`tabular-nums ${gauge.used === null ? 'text-faint' : GAUGE_TEXT[gauge.level]}`}>
            {gauge.percent !== null ? `${gauge.percent}%` : '—'}
          </span>
        </div>
        <GaugeBar gauge={gauge} className="h-1.5 w-full" />
        <div className="mt-1.5 text-[11px] text-muted">{gauge.detail}</div>
      </div>
      <dl className="mt-3 space-y-1.5 border-t border-border pt-3">
        {detail.rows.map((row) => (
          <div key={row.label} className="flex items-baseline gap-3">
            <dt className="w-[76px] shrink-0 text-[11px] text-muted">{row.label}</dt>
            <dd className="flex min-w-0 flex-1 items-baseline justify-end gap-1.5 whitespace-nowrap text-right">
              <span
                className={row.label === 'Directory' ? 'min-w-0 truncate' : 'shrink-0'}
                title={row.label === 'Directory' ? row.value : undefined}
              >
                {row.label === 'Directory' ? middleTruncate(row.value, DIR_MAX_CHARS) : row.value}
              </span>
              {row.hint ? <span className="min-w-0 overflow-hidden text-ellipsis text-[11px] text-faint">{row.hint}</span> : null}
            </dd>
          </div>
        ))}
      </dl>
    </div>,
    document.body,
  );
}
