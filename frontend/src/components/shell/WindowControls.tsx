import { PanelLeft, PanelRight, Search } from 'lucide-react';
import { paletteKeys } from '../../lib/keyNames';
import type { ReactNode } from 'react';

const ICON_BTN =
  'inline-flex h-7 w-7 shrink-0 items-center justify-center rounded-md text-muted transition-colors hover:text-fg hover:bg-fg/10';

/** Sidebar show/hide toggle for the start of the top tab strip. */
export function SidebarToggleButton({ open, onToggle }: { open: boolean; onToggle: () => void }) {
  return (
    <button type="button" aria-label={open ? 'Hide sidebar' : 'Show sidebar'} aria-pressed={open} title={open ? 'Hide sidebar' : 'Show sidebar'} onClick={onToggle} className={ICON_BTN}>
      <PanelLeft size={15} />
    </button>
  );
}

export interface TrailingWindowControlsProps {
  pinned?: ReactNode;
  onOpenPalette: () => void;
  rightPanelOpen: boolean;
  onToggleRightPanel?: () => void;
}

/** Pinned chips, search and the review-panel toggle for the end of the top tab strip. */
export function TrailingWindowControls({ pinned, onOpenPalette, rightPanelOpen, onToggleRightPanel }: TrailingWindowControlsProps) {
  return (
    <>
      {pinned}
      <button type="button" aria-label="Open command palette" title={`Search (${paletteKeys()})`} onClick={onOpenPalette} className={ICON_BTN}>
        <Search size={14} />
      </button>
      {onToggleRightPanel ? (
        <button
          type="button"
          aria-label={rightPanelOpen ? 'Hide review panel' : 'Show review panel'}
          aria-pressed={rightPanelOpen}
          title={rightPanelOpen ? 'Hide review panel' : 'Show review panel'}
          onClick={onToggleRightPanel}
          className={ICON_BTN}
        >
          <PanelRight size={15} />
        </button>
      ) : null}
    </>
  );
}
