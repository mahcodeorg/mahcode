import { clsx } from 'clsx';
import { KeyRound, ShieldAlert } from 'lucide-react';
import {
  RELAY_REVOKED_MESSAGE,
  TOKEN_REJECTED_MESSAGE,
  formatRetryIn,
  throttledMessage,
  type AuthState,
} from '../../store/authState';

/** Short status text for compact places (sidebar footer, server list). */
export function authStatusText(state: AuthState, now: number): string | null {
  if (state.kind === 'token_rejected') return 'token rejected';
  if (state.kind === 'throttled') return `locked out · ${formatRetryIn(state.until, now)}`;
  return null;
}

/**
 * Banner for a server whose token was rejected (with a button to edit it) or
 * that is throttled after repeated failures (with a live countdown).
 */
export function AuthNotice({
  state,
  now,
  onEditServer,
  relay = false,
  className,
}: {
  state: AuthState;
  now: number;
  onEditServer?: () => void;
  /** Relay server: the device was revoked; the action is "Pair again". */
  relay?: boolean;
  className?: string;
}) {
  if (state.kind === 'ok') return null;
  const rejected = state.kind === 'token_rejected';
  return (
    <div
      role="alert"
      className={clsx(
        'flex flex-wrap items-center justify-center gap-2 border-b px-3 py-1.5 text-xs text-fg',
        rejected ? 'border-danger/30 bg-danger/5' : 'border-warn/30 bg-warn/10',
        className,
      )}
    >
      {rejected ? <KeyRound className="h-3.5 w-3.5 text-danger" /> : <ShieldAlert className="h-3.5 w-3.5 text-warn" />}
      <span>{rejected ? (relay ? RELAY_REVOKED_MESSAGE : TOKEN_REJECTED_MESSAGE) : throttledMessage(state.until, now)}</span>
      {rejected && onEditServer && (
        <button type="button" className="font-medium underline" onClick={onEditServer}>
          {relay ? 'Pair again' : 'Update token'}
        </button>
      )}
    </div>
  );
}
