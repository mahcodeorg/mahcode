import { X } from 'lucide-react';
import { useEffect, type ReactNode } from 'react';
import { createPortal } from 'react-dom';
import { IconButton } from './primitives';

/** Modal dialog: bottom sheet on phones, centered card on wider screens. */
export function Sheet({
  title,
  onClose,
  children,
  footer,
  size = 'md',
  animatedBorder = false,
}: {
  title: string;
  onClose: () => void;
  children: ReactNode;
  footer?: ReactNode;
  size?: 'md' | 'lg';
  animatedBorder?: boolean;
}) {
  const maxWidth = size === 'lg' ? 'sm:max-w-2xl' : 'sm:max-w-md';
  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if (event.key === 'Escape') onClose();
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [onClose]);

  // Portaled so a transformed ancestor (e.g. the mobile drawer) can't trap it.
  return createPortal(
    <div className="fixed inset-0 z-modal flex items-end justify-center sm:items-center" role="dialog" aria-modal="true" aria-label={title}>
      <button type="button" aria-label="Close dialog" className="absolute inset-0 cursor-default bg-black/40" onClick={onClose} />
      <div
        className={`relative flex max-h-[90dvh] w-full flex-col rounded-t-2xl border shadow-xl sm:rounded-2xl ${maxWidth} ${
          animatedBorder ? 'snake-border bg-border/60' : 'border-border bg-surface'
        }`}
      >
        <div
          className={`relative z-10 flex min-h-0 flex-1 flex-col bg-surface ${
            animatedBorder ? 'rounded-t-[calc(1rem-1.5px)] sm:rounded-[calc(1rem-1.5px)]' : 'rounded-t-2xl sm:rounded-2xl'
          }`}
        >
          <div className="flex items-center justify-between border-b border-border py-2 pl-5 pr-2">
            <h2 className="text-base font-semibold">{title}</h2>
            <IconButton label="Close" onClick={onClose}>
              <X className="h-5 w-5" />
            </IconButton>
          </div>
          <div className="scroll-thin flex-1 overflow-y-auto px-5 py-4">{children}</div>
          {footer && <div className="border-t border-border px-5 pt-3 pb-[calc(var(--safe-bottom)+12px)]">{footer}</div>}
        </div>
      </div>
    </div>,
    document.body,
  );
}
