import { X } from 'lucide-react';
import { useEffect, useRef, useState, type ReactNode } from 'react';
import { createPortal } from 'react-dom';
import { IconButton } from './primitives';
import { SheetGrabber } from './SheetGrabber';
import { useSwipeDismiss } from './useSwipeDismiss';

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
  const panelRef = useRef<HTMLDivElement>(null);
  const backdropRef = useRef<HTMLButtonElement>(null);
  // Phones only: on wider screens the sheet is a centred card.
  const [phone] = useState(() => typeof window !== 'undefined' && !window.matchMedia('(min-width: 640px)').matches);
  useSwipeDismiss(panelRef, onClose, { enabled: phone, backdropRef });
  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if (event.key === 'Escape') onClose();
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [onClose]);

  // Portaled so a transformed ancestor (e.g. the mobile drawer) can't trap it.
  return createPortal(
    <div className="kb-dialog fixed inset-0 z-modal flex items-end justify-center sm:items-center" role="dialog" aria-modal="true" aria-label={title}>
      <button ref={backdropRef} type="button" aria-label="Close dialog" className="absolute inset-0 cursor-default bg-black/40" onClick={onClose} />
      <div
        ref={panelRef}
        className={`kb-max relative flex max-h-[90dvh] w-full flex-col rounded-t-xl border shadow-floating sm:rounded-xl ${maxWidth} ${
          animatedBorder ? 'snake-border bg-border/60' : 'border-border/60 bg-panel'
        }`}
      >
        <div
          className={`relative z-10 flex min-h-0 flex-1 flex-col bg-panel ${
            animatedBorder ? 'rounded-t-[10.5px] sm:rounded-[10.5px]' : 'rounded-t-xl sm:rounded-xl'
          }`}
        >
          <SheetGrabber className="sm:hidden" />
          <div className="flex items-center justify-between border-b border-border/60 py-2 pl-5 pr-2">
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
