import { X } from 'lucide-react';
import { useEffect } from 'react';
import { createPortal } from 'react-dom';
import { BotAvatar } from './BotAvatar';
import { BotAvatarPicker } from './BotAvatarPicker';
import { BOT_AVATAR_COUNT, isAnimatedBotAvatar, parseBotAvatarIndex } from './botVisuals';

export interface BotAvatarPickerModalProps {
  open: boolean;
  value: string;
  saving?: boolean;
  onSelect: (icon: string) => void;
  onClose: () => void;
}

/**
 * Spacious centered modal for choosing a bot avatar across animated strips and
 * static sprite sheets, rendered via a portal to `document.body` so it escapes
 * floating cards.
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

  const selectedIndex = parseBotAvatarIndex(value);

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
              sizeClass={isAnimatedBotAvatar(value) ? 'h-16 w-16' : 'h-14 w-14'}
              alt="Selected bot avatar"
            />
            <div className="min-w-0">
              <h2 className="truncate text-[15px] font-semibold text-fg">Choose bot avatar</h2>
              <p className="text-[12px] text-muted tabular-nums">
                Selected #{selectedIndex + 1} / {BOT_AVATAR_COUNT}
              </p>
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
          gridClassName="grid-cols-[repeat(auto-fill,minmax(52px,1fr))] max-h-[55vh]"
        />
      </div>
    </div>,
    document.body,
  );
}
