import { Lock, Settings2, Square } from 'lucide-react';
import type { ReactNode } from 'react';
import type { SessionStatus } from '../../../api/types';

export const PRIVATE_TITLE = 'This bot is private';
export const PRIVATE_HIDDEN_NOT_ENCRYPTED =
  'The chat is hidden in this app, not encrypted: anyone with access to the database on this computer can still read it.';

/** Stands where the transcript and composer of a private chat would be. */
export function PrivateChatView({
  status,
  running,
  compacting,
  onStop,
  onOpenSettings,
  children,
  requests,
}: {
  status?: SessionStatus;
  running: boolean;
  compacting: boolean;
  onStop: () => void;
  onOpenSettings?: () => void;
  /** Controls that stay usable, such as the model picker. */
  children?: ReactNode;
  /** Folder requests: they can be answered while the chat is hidden. */
  requests?: ReactNode;
}) {
  const working = running || compacting;
  const label = compacting ? 'Compacting' : running ? 'Working' : status === 'faulted' ? 'Failed' : 'Idle';
  return (
    <div className="pb-safe flex min-h-0 flex-1 flex-col items-center [justify-content:safe_center] gap-4 overflow-y-auto px-4 py-10 text-center">
      {requests ? <div className="flex w-full max-w-xl flex-col items-center text-left">{requests}</div> : null}
      <div className="flex h-14 w-14 items-center justify-center rounded-2xl bg-fg/[0.05] ring-1 ring-fg/[0.08]">
        <Lock className="h-6 w-6 text-muted" aria-hidden />
      </div>
      <div className="max-w-sm space-y-1.5">
        <h2 className="text-[17px] font-semibold tracking-tight text-fg">{PRIVATE_TITLE}</h2>
        <p className="text-[13px] leading-relaxed text-muted">{PRIVATE_HIDDEN_NOT_ENCRYPTED}</p>
      </div>
      <p role="status" className="inline-flex items-center gap-2 text-[12.5px] text-muted">
        <span
          aria-hidden
          className={
            working
              ? 'h-2 w-2 animate-pulse rounded-full bg-accent'
              : status === 'faulted'
                ? 'h-2 w-2 rounded-full bg-danger'
                : 'h-2 w-2 rounded-full bg-faint'
          }
        />
        {label}
      </p>
      <div className="flex flex-wrap items-center justify-center gap-2">
        {children}
        {working && (
          <button
            type="button"
            onClick={onStop}
            className="inline-flex min-h-[36px] items-center gap-1.5 rounded-xl bg-fg/[0.06] px-3.5 text-[12.5px] font-medium text-fg ring-1 ring-fg/[0.08] hover:bg-fg/[0.1]"
          >
            <Square className="h-3 w-3 fill-current" aria-hidden />
            Stop
          </button>
        )}
        {onOpenSettings && (
          <button
            type="button"
            onClick={onOpenSettings}
            className="inline-flex min-h-[36px] items-center gap-1.5 rounded-xl bg-fg/[0.06] px-3.5 text-[12.5px] font-medium text-fg ring-1 ring-fg/[0.08] hover:bg-fg/[0.1]"
          >
            <Settings2 className="h-3.5 w-3.5" aria-hidden />
            Settings
          </button>
        )}
      </div>
    </div>
  );
}
