import { Lock, LockOpen } from 'lucide-react';
import { useState, type ReactNode } from 'react';
import type { BotPermissions, PermissionInfo } from '../../api/bots';
import { isLocked, togglePermission } from './permissionState';

export const COMMANDS_NOTE = 'With commands allowed, the file limits cannot hold.';
export const LOCK_LABEL = 'Locked to its folder';
export const LOCK_HELP =
  'It reaches only its own folder and the ones you allow, whoever asks. Only you can change that.';
export const UNLOCK_WARNING =
  'Unlocked, this bot can read and change any file you can. Anyone who can message it can ask it to.';
export const NEEDS_UNLOCK_NOTE = 'No effect while locked. Needs the lock off.';

export interface PermissionSwitchesProps {
  items: readonly PermissionInfo[];
  value: BotPermissions;
  onChange: (next: BotPermissions) => void;
  disabled?: boolean;
  error?: string | null;
  /** Shown under the lock while it is on. */
  lockedExtra?: ReactNode;
}

const WARN = 'block text-[11px] leading-snug text-warn';

/** The lock: on while "Files elsewhere" is off. Unlocking asks first. */
function LockRow({
  item,
  items,
  value,
  onChange,
  disabled,
  lockedExtra,
}: Omit<PermissionSwitchesProps, 'error'> & { item: PermissionInfo }) {
  const [asking, setAsking] = useState(false);
  const locked = isLocked(value);
  // Without files at all there is nothing to unlock.
  const blocked = item.requires != null && !value[item.requires];
  const id = `bot-permission-${item.key}`;
  const Icon = locked ? Lock : LockOpen;
  const flip = (lock: boolean) => {
    if (!lock) return setAsking(true);
    setAsking(false);
    onChange(togglePermission(value, items, item.key, false));
  };
  return (
    <li className="px-3 py-2">
      <div className="flex items-start gap-3">
        <label htmlFor={id} className="min-w-0 flex-1 cursor-pointer space-y-0.5">
          <span className="flex items-center gap-1.5 text-[12.5px] font-medium text-fg">
            <Icon className="h-3.5 w-3.5 shrink-0 text-muted" aria-hidden />
            {LOCK_LABEL}
          </span>
          <span className="block text-[11px] leading-snug text-muted">{LOCK_HELP}</span>
          {!locked ? <span className={WARN}>{UNLOCK_WARNING}</span> : null}
          {locked && item.locked_note ? <span className={WARN}>{item.locked_note}</span> : null}
          {!locked && item.note ? <span className={WARN}>{item.note}</span> : null}
        </label>
        <input
          id={id}
          type="checkbox"
          role="switch"
          checked={locked}
          disabled={disabled || blocked}
          onChange={(e) => flip(e.target.checked)}
          className="mt-1 h-4 w-4 shrink-0 accent-[rgb(var(--accent))]"
        />
      </div>
      {asking && locked ? (
        <div role="alertdialog" aria-label="Unlock this bot" className="mt-2 rounded-md border border-warn/40 p-2">
          <p className="text-[11.5px] leading-snug text-warn">{UNLOCK_WARNING}</p>
          <div className="mt-2 flex flex-wrap gap-2">
            <button
              type="button"
              onClick={() => setAsking(false)}
              className="rounded-md border border-border px-2.5 py-1 text-[11.5px] font-medium text-fg hover:bg-fg/5"
            >
              Keep it locked
            </button>
            <button
              type="button"
              onClick={() => {
                setAsking(false);
                onChange(togglePermission(value, items, item.key, true));
              }}
              className="rounded-md border border-warn/50 px-2.5 py-1 text-[11.5px] font-medium text-warn hover:bg-warn/10"
            >
              Unlock
            </button>
          </div>
        </div>
      ) : null}
      {locked && !blocked ? lockedExtra : null}
    </li>
  );
}

/** The on/off switches of a personal bot, with what the model cannot enforce. */
export function PermissionSwitches({
  items,
  value,
  onChange,
  disabled = false,
  error = null,
  lockedExtra,
}: PermissionSwitchesProps) {
  if (error) {
    return (
      <p role="alert" className="px-3 py-2 text-[11px] text-danger">
        {error}
      </p>
    );
  }
  const locked = isLocked(value);
  return (
    <ul className="divide-y divide-border/60" aria-label="Permissions">
      {items.map((item) => {
        if (item.key === 'files_elsewhere') {
          return (
            <LockRow
              key={item.key}
              item={item}
              items={items}
              value={value}
              onChange={onChange}
              disabled={disabled}
              lockedExtra={lockedExtra}
            />
          );
        }
        const blocked = item.requires != null && !value[item.requires];
        const on = Boolean(value[item.key]) && !blocked;
        const waiting = locked && Boolean(item.needs_unlock);
        const note = locked ? item.locked_note : item.note;
        const id = `bot-permission-${item.key}`;
        return (
          <li key={item.key} className="flex items-start gap-3 px-3 py-2">
            <label htmlFor={id} className="min-w-0 flex-1 cursor-pointer space-y-0.5">
              <span className="block text-[12.5px] font-medium text-fg">{item.label}</span>
              <span className="block text-[11px] leading-snug text-muted">{item.help}</span>
              {item.key === 'commands' && on && !locked ? (
                <span className={WARN}>{COMMANDS_NOTE}</span>
              ) : null}
              {waiting ? <span className={WARN}>{NEEDS_UNLOCK_NOTE}</span> : null}
              {note ? <span className={WARN}>{note}</span> : null}
            </label>
            <input
              id={id}
              type="checkbox"
              role="switch"
              checked={on}
              disabled={disabled || blocked || waiting}
              onChange={(e) => onChange(togglePermission(value, items, item.key, e.target.checked))}
              className="mt-1 h-4 w-4 shrink-0 accent-[rgb(var(--accent))]"
            />
          </li>
        );
      })}
    </ul>
  );
}
