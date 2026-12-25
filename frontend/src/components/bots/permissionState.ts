// Switch state of a personal bot: what is on, and what changes when one flips.

import { PERMISSION_KEYS, type BotPermissions, type PermissionInfo, type PermissionKey } from '../../api/bots';

export function defaultPermissions(items: readonly PermissionInfo[]): BotPermissions {
  return Object.fromEntries(items.map((item) => [item.key, item.default]));
}

export function samePermissions(a: BotPermissions, b: BotPermissions): boolean {
  return PERMISSION_KEYS.every((key) => Boolean(a[key]) === Boolean(b[key]));
}

/** Locked to its folder: "Files elsewhere" is off. */
export function isLocked(value: BotPermissions): boolean {
  return !(value.files && value.files_elsewhere);
}

/** Flip one switch; switching off another's requirement switches that off too. */
export function togglePermission(
  current: BotPermissions,
  items: readonly PermissionInfo[],
  key: PermissionKey,
  on: boolean,
): BotPermissions {
  const next: BotPermissions = { ...current, [key]: on };
  if (!on) {
    for (const item of items) {
      if (item.requires === key) next[item.key] = false;
    }
  }
  return next;
}
