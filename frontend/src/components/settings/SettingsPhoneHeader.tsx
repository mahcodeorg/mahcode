import { Menu, X } from 'lucide-react';
import type { RefObject } from 'react';
import { IconButton } from '../ui/primitives';

export interface SettingsPhoneHeaderProps {
  /** Small line above the title: what these sections belong to. */
  context: string;
  title: string;
  /** Absent when there is only one section. */
  menu?: {
    open: boolean;
    panelId: string;
    buttonRef: RefObject<HTMLButtonElement | null>;
    onOpen: () => void;
    /** Point the menu out until it has been opened once. */
    hint: boolean;
    onDismissHint: () => void;
  };
  closeLabel: string;
  closeDisabled: boolean;
  onClose: () => void;
}

/** Phone title bar: menu button, the current section, close. */
export function SettingsPhoneHeader({ context, title, menu, closeLabel, closeDisabled, onClose }: SettingsPhoneHeaderProps) {
  return (
    <div className="shrink-0 border-b border-fg/[0.06] bg-fg/[0.02] pt-[var(--safe-top)]">
      <div className="flex items-center gap-2.5 px-2.5 py-2">
        {menu ? (
          <IconButton
            ref={menu.buttonRef}
            label="Open menu"
            aria-expanded={menu.open}
            aria-controls={menu.panelId}
            onClick={menu.onOpen}
            className="rounded-xl bg-fg/[0.06] text-fg ring-1 ring-fg/[0.08]"
          >
            <Menu className="h-5 w-5" />
          </IconButton>
        ) : null}
        <div className={menu ? 'min-w-0 flex-1' : 'min-w-0 flex-1 pl-2'}>
          <div className="truncate text-[11px] leading-tight text-muted">{context}</div>
          <h1 className="truncate text-[17px] leading-snug font-semibold tracking-tight text-fg">{title}</h1>
        </div>
        <IconButton label={closeLabel} onClick={onClose} disabled={closeDisabled}>
          <X className="h-5 w-5" />
        </IconButton>
      </div>
      {menu?.hint ? (
        <div className="relative mx-2.5 mb-2.5">
          <span aria-hidden="true" className="absolute -top-[5px] left-[18px] z-10 h-2.5 w-2.5 rotate-45 border-t border-l border-accent/50 bg-raised" />
          <button
            type="button"
            onClick={menu.onDismissHint}
            className="relative flex min-h-11 w-full items-center justify-between gap-3 rounded-xl border border-accent/50 bg-raised px-3.5 py-2 text-left text-[12.5px] leading-snug text-fg"
          >
            <span>More sections are in this menu. Tap it, or swipe right.</span>
            <span className="shrink-0 font-semibold text-accent">Got it</span>
          </button>
        </div>
      ) : null}
    </div>
  );
}
