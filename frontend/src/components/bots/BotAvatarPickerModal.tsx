import { X } from 'lucide-react';
import { useEffect } from 'react';
import { createPortal } from 'react-dom';
import { BotAvatar } from './BotAvatar';
import { BotAvatarPicker } from './BotAvatarPicker';
import { resolveBotAvatarDisplay } from './botVisuals';

export interface BotAvatarPickerModalProps {
  open: boolean;
  value: string;
  saving?: boolean;
  onSelect: (icon: string) => void;
  onClose: () => void;
}

/**
 * Spacious centered modal for choosing an animated robot avatar, rendered via
 * a portal to `document.body` so it escapes floating cards.
 */
export function BotAvatarPickerModal({
  open,
  value,
  saving = false,
  onSelect,
  onClose,
}: BotAvatarPickerModalProps) {
  useEffect(() => {
    if (!open) return;
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === 'Escape') {
        event.preventDefault();
        onClose();
      }
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [open, onClose]);

  if (!open || typeof document === 'undefined') return null;

  const selected = resolveBotAvatarDisplay(value);

  return createPortal(
    <div
      role="dialog"
      aria-modal="true"
      aria-label="Choose bot avatar"
      className="fixed inset-0 z-50 flex items-center justify-center bg-black/50 p-4"
      onClick={(event) => {
        if (event.target === event.currentTarget && !saving) onClose();
      }}
    >
      <div className="flex max-h-[82vh] w-[min(92vw,680px)] flex-col rounded-xl border border-border bg-[rgb(var(--panel))] p-5 shadow-floating">
        <div className="mb-4 flex items-center justify-between gap-3">
          <div className="flex min-w-0 items-center gap-3">
            <BotAvatar
              icon={value}
              sizeClass="h-16 w-16"
              alt="Selected bot avatar"
            />
            <div className="min-w-0">
              <h2 className="truncate text-[15px] font-semibold text-fg">Choose bot avatar</h2>
              <div className="mt-0.5 flex items-center gap-2">
                <p className="truncate text-[12px] text-muted">{selected.label}</p>
                <span className="rounded-full bg-fg/[0.065] px-2 py-0.5 text-[10px] font-medium text-muted ring-1 ring-fg/[0.07]">
                  {selected.categoryLabel}
                </span>
              </div>
            </div>
          </div>
          <button
            type="button"
            onClick={onClose}
            disabled={saving}
            aria-label="Close"
            className="flex h-8 w-8 shrink-0 items-center justify-center rounded-md text-muted transition-colors hover:bg-fg/10 hover:text-fg disabled:opacity-50"
          >
            <X className="h-4 w-4" aria-hidden />
          </button>
        </div>

        <BotAvatarPicker
          value={value}
          onChange={(icon) => {
            onSelect(icon);
            onClose();
          }}
          gridClassName="max-h-[55vh]"
        />
      </div>
    </div>,
    document.body,
  );
}
