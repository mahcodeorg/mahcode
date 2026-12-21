import { clsx } from 'clsx';
import { ClipboardCopy, ClipboardPaste, History, MoreHorizontal, Pencil } from 'lucide-react';
import { useEffect, useRef, useState, type ReactNode } from 'react';
import { FONT_MAX, FONT_MIN } from '../../lib/termTouch';

interface TerminalMenuProps {
  fontSize: number;
  onFontSize: (size: number) => void;
  onCopy: () => void;
  onPaste: () => void;
  onRename?: () => void;
  saveHistory?: boolean;
  onToggleHistory?: () => void;
}

/** Every control cancels pointerdown so xterm keeps focus and the keyboard stays up. */
const keepFocus = (e: React.PointerEvent) => e.preventDefault();

function Item({ icon, label, onClick, pressed }: { icon: ReactNode; label: string; onClick: () => void; pressed?: boolean }) {
  return (
    <button
      type="button"
      role="menuitem"
      aria-pressed={pressed}
      onPointerDown={keepFocus}
      onClick={onClick}
      className={clsx(
        'flex min-h-[44px] w-full items-center gap-3 rounded-lg px-3 text-left text-sm active:bg-white/15',
        pressed ? 'text-accent' : 'text-white/90',
      )}
    >
      {icon}
      {label}
    </button>
  );
}

/** Touch overflow menu: font size, copy/paste, rename, history. */
export function TerminalMenu({ fontSize, onFontSize, onCopy, onPaste, onRename, saveHistory, onToggleHistory }: TerminalMenuProps) {
  const [open, setOpen] = useState(false);
  const rootRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (!open) return;
    const onDown = (e: PointerEvent) => {
      if (!rootRef.current?.contains(e.target as Node)) setOpen(false);
    };
    document.addEventListener('pointerdown', onDown, true);
    return () => document.removeEventListener('pointerdown', onDown, true);
  }, [open]);

  const run = (fn: () => void) => () => {
    setOpen(false);
    fn();
  };
  const sizeButton = 'inline-flex h-11 w-12 items-center justify-center rounded-lg border border-white/10 bg-white/[0.06] font-medium text-white/90 active:bg-white/20 disabled:opacity-40';

  return (
    <div ref={rootRef} className="relative">
      <button
        type="button"
        aria-label="Terminal actions"
        aria-haspopup="menu"
        aria-expanded={open}
        onPointerDown={keepFocus}
        onClick={() => setOpen((v) => !v)}
        className="inline-flex h-9 w-10 items-center justify-center rounded-lg text-white/80 active:bg-white/15"
      >
        <MoreHorizontal className="h-5 w-5" />
      </button>
      {open && (
        <div
          role="menu"
          className="absolute right-0 top-full z-popover mt-1.5 w-60 rounded-md border border-border/60 bg-panel p-1.5 text-fg shadow-floating"
        >
          <div className="flex items-center justify-between gap-2 px-1.5 pb-1.5">
            <button
              type="button"
              aria-label="Smaller font"
              disabled={fontSize <= FONT_MIN}
              onPointerDown={keepFocus}
              onClick={() => onFontSize(fontSize - 1)}
              className={sizeButton}
            >
              A−
            </button>
            <span className="font-mono text-sm tabular-nums text-white/80">{fontSize}px</span>
            <button
              type="button"
              aria-label="Larger font"
              disabled={fontSize >= FONT_MAX}
              onPointerDown={keepFocus}
              onClick={() => onFontSize(fontSize + 1)}
              className={sizeButton}
            >
              A+
            </button>
          </div>
          <Item icon={<ClipboardCopy className="h-4 w-4" />} label="Copy (selection or screen)" onClick={run(onCopy)} />
          <Item icon={<ClipboardPaste className="h-4 w-4" />} label="Paste" onClick={run(onPaste)} />
          {onRename && <Item icon={<Pencil className="h-4 w-4" />} label="Rename tab" onClick={run(onRename)} />}
          {onToggleHistory && (
            <Item
              icon={<History className="h-4 w-4" />}
              label={saveHistory ? 'History saved (tap to stop)' : 'Save history across restarts'}
              pressed={saveHistory}
              onClick={run(onToggleHistory)}
            />
          )}
        </div>
      )}
    </div>
  );
}
