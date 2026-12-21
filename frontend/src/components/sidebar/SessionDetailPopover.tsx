import { useLayoutEffect, useRef, useState, type RefObject } from 'react';
import { createPortal } from 'react-dom';
import { GaugeBar } from './SessionCardGauge';
import type { SessionDetail } from './sessionCardStats';

const WIDTH = 288;
const GAP = 8;
const MARGIN = 8;

export interface PanelPosition {
  left: number;
  top: number;
}

/** Place the panel right of the anchor, top-aligned, clamped to the viewport (flips left if needed). */
export function placeDetailPanel(
  anchor: { top: number; left: number; right: number },
  panel: { width: number; height: number },
  viewport: { width: number; height: number },
): PanelPosition {
  let left = anchor.right + GAP;
  if (left + panel.width > viewport.width - MARGIN) {
    left = Math.max(MARGIN, anchor.left - GAP - panel.width);
  }
  const top = Math.min(Math.max(MARGIN, anchor.top), Math.max(MARGIN, viewport.height - panel.height - MARGIN));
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
  return createPortal(
    <div
      ref={panelRef}
      role="tooltip"
      data-testid="session-detail-panel"
      style={{ position: 'fixed', width: WIDTH, left: pos?.left ?? 0, top: pos?.top ?? 0, visibility: pos ? 'visible' : 'hidden' }}
      className="pointer-events-none z-50 rounded-lg border border-border bg-raised p-3 text-[12px] text-fg shadow-xl"
    >
      <div className="truncate font-medium">{detail.title}</div>
      <div className="mt-0.5 flex items-center gap-2 text-[11px] text-muted">
        <span>{detail.statusLabel}</span>
        {detail.model ? <span className="min-w-0 truncate font-mono">{detail.model}</span> : null}
      </div>
      <div className="mt-2.5">
        <div className="mb-1 flex items-center justify-between text-[11px] text-muted">
          <span>Context</span>
          <span className="font-mono tabular-nums text-fg">{gauge.percent !== null ? `${gauge.percent}%` : '—'}</span>
        </div>
        <GaugeBar gauge={gauge} className="h-1 w-full" />
        <div className="mt-1 text-[11px] text-muted">{gauge.detail}</div>
      </div>
      <dl className="mt-2.5 space-y-1.5 border-t border-border pt-2.5">
        {detail.rows.map((row) => (
          <div key={row.label} className="flex items-baseline justify-between gap-3">
            <dt className="shrink-0 text-[11px] text-muted">{row.label}</dt>
            <dd className="min-w-0 text-right">
              <span className="break-words">{row.value}</span>
              {row.hint ? <span className="ml-1.5 text-[11px] text-faint">{row.hint}</span> : null}
            </dd>
          </div>
        ))}
      </dl>
    </div>,
    document.body,
  );
}
