import type { BotPermissions, PermissionInfo } from '../../api/bots';
import { togglePermission } from './permissionState';

export const COMMANDS_NOTE = 'With commands allowed, the file limits cannot hold.';

export interface PermissionSwitchesProps {
  items: readonly PermissionInfo[];
  value: BotPermissions;
  onChange: (next: BotPermissions) => void;
  disabled?: boolean;
  error?: string | null;
}

/** The on/off switches of a personal bot, with what the model cannot enforce. */
export function PermissionSwitches({
  items,
  value,
  onChange,
  disabled = false,
  error = null,
}: PermissionSwitchesProps) {
  if (error) {
    return (
      <p role="alert" className="px-3 py-2 text-[11px] text-danger">
        {error}
      </p>
    );
  }
  return (
    <ul className="divide-y divide-border/60" aria-label="Permissions">
      {items.map((item) => {
        const blocked = item.requires != null && !value[item.requires];
        const on = Boolean(value[item.key]) && !blocked;
        const id = `bot-permission-${item.key}`;
        return (
          <li key={item.key} className="flex items-start gap-3 px-3 py-2">
            <label htmlFor={id} className="min-w-0 flex-1 cursor-pointer space-y-0.5">
              <span className="block text-[12.5px] font-medium text-fg">{item.label}</span>
              <span className="block text-[11px] leading-snug text-muted">{item.help}</span>
              {item.key === 'commands' && on ? (
                <span className="block text-[11px] leading-snug text-warn">{COMMANDS_NOTE}</span>
              ) : null}
              {item.note ? (
                <span className="block text-[11px] leading-snug text-warn">{item.note}</span>
              ) : null}
            </label>
            <input
              id={id}
              type="checkbox"
              role="switch"
              checked={on}
              disabled={disabled || blocked}
              onChange={(e) => onChange(togglePermission(value, items, item.key, e.target.checked))}
              className="mt-1 h-4 w-4 shrink-0 accent-[rgb(var(--accent))]"
            />
          </li>
        );
      })}
    </ul>
  );
}
