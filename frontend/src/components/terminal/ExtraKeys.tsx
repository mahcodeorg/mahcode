import { clsx } from 'clsx';
import { EXTRA_KEYS, type ExtraKeyId, type Modifiers } from '../../lib/termKeys';

interface ExtraKeysProps {
  modifiers: Modifiers;
  onKey: (id: ExtraKeyId) => void;
  onToggleModifier: (id: 'ctrl' | 'alt') => void;
  /** Pad for the home indicator when the keyboard is closed. */
  safeBottom?: boolean;
  className?: string;
}

/**
 * Esc/Tab/Ctrl/Alt/arrows/symbols bar docked above the on-screen keyboard.
 * Buttons cancel `pointerdown` so xterm's hidden textarea keeps focus and the
 * keyboard stays open; the bar scrolls horizontally when it doesn't fit.
 */
export function ExtraKeys({ modifiers, onKey, onToggleModifier, safeBottom, className }: ExtraKeysProps) {
  return (
    <div
      role="toolbar"
      aria-label="Terminal keys"
      className={clsx(
        'no-scrollbar flex shrink-0 touch-pan-x items-center gap-1 overflow-x-auto overscroll-x-contain border-t border-white/10 bg-[#111216] px-1.5 py-1',
        safeBottom && 'pb-safe',
        className,
      )}
    >
      {EXTRA_KEYS.map((key) => {
        const active = key.modifier && (key.id === 'ctrl' ? modifiers.ctrl : modifiers.alt);
        return (
          <button
            key={key.id}
            type="button"
            aria-label={key.aria}
            aria-pressed={key.modifier ? Boolean(active) : undefined}
            data-key={key.id}
            onPointerDown={(e) => e.preventDefault()}
            onClick={() => {
              if (key.id === 'ctrl' || key.id === 'alt') onToggleModifier(key.id);
              else onKey(key.id);
            }}
            className={clsx(
              'inline-flex min-h-[44px] min-w-[44px] shrink-0 select-none items-center justify-center rounded-lg border px-2.5 font-mono text-sm transition-colors',
              active
                ? 'border-accent bg-accent text-accent-fg'
                : 'border-white/10 bg-white/[0.06] text-white/90 active:bg-white/20',
            )}
          >
            {key.label}
          </button>
        );
      })}
    </div>
  );
}
