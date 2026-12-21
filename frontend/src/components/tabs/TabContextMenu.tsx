import { useEffect } from 'react';

export interface TabContextMenuProps {
  x: number;
  y: number;
  canSplit: boolean;
  onSplit: (dir: 'row' | 'column') => void;
  onClose: () => void;
  onDismiss: () => void;
}

/** Minimal right-click menu for a tab: split right/down and close. */
export function TabContextMenu({ x, y, canSplit, onSplit, onClose, onDismiss }: TabContextMenuProps) {
  useEffect(() => {
    const off = () => onDismiss();
    const onKey = (e: KeyboardEvent) => e.key === 'Escape' && onDismiss();
    window.addEventListener('mousedown', off);
    window.addEventListener('blur', off);
    window.addEventListener('keydown', onKey);
    return () => {
      window.removeEventListener('mousedown', off);
      window.removeEventListener('blur', off);
      window.removeEventListener('keydown', onKey);
    };
  }, [onDismiss]);
  const item = 'block w-full rounded px-2.5 py-1.5 text-left text-[12px] disabled:opacity-40 disabled:hover:bg-transparent hover:bg-fg/10';
  return (
    <div
      role="menu"
      style={{ left: x, top: y }}
      onMouseDown={(e) => e.stopPropagation()}
      className="fixed z-popover w-40 rounded-md border border-border/60 bg-panel p-1 text-fg shadow-floating"
    >
      <button type="button" role="menuitem" disabled={!canSplit} className={item} onClick={() => { onSplit('row'); onDismiss(); }}>
        Split right
      </button>
      <button type="button" role="menuitem" disabled={!canSplit} className={item} onClick={() => { onSplit('column'); onDismiss(); }}>
        Split down
      </button>
      <button type="button" role="menuitem" className={item} onClick={() => { onClose(); onDismiss(); }}>
        Close tab
      </button>
    </div>
  );
}
