import { useRef, type ReactNode } from 'react';
import { Menu } from '../ui/Menu';
import type { MenuPoint } from './sidebarActions';

/** An action menu opened at a screen point (right-click position or a "⋯" button corner). */
export function PointMenu({ at, label, onClose, children }: { at: MenuPoint; label: string; onClose: () => void; children: ReactNode }) {
  const anchorRef = useRef<HTMLSpanElement>(null);
  return (
    <>
      <span
        ref={anchorRef}
        aria-hidden
        style={{ position: 'fixed', left: at.x, top: at.y, width: 1, height: 1, pointerEvents: 'none' }}
      />
      <Menu anchorRef={anchorRef} onClose={onClose} label={label} align="start">
        {children}
      </Menu>
    </>
  );
}
