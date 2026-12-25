// Switch state of a personal bot: what is on, and what changes when one flips.

import { PERMISSION_KEYS, type BotPermissions, type PermissionInfo, type PermissionKey } from '../../api/bots';
import type { ModelInfo } from '../../api/types';
import { externalEngine } from '../ui/EngineIcon';

export type LockedBotRestrictedEngine = 'antigravity' | 'codex';

export const LOCKED_BOT_MODEL_REASON = 'Unlock folder to use';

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

/**
 * External CLI engine that a locked personal bot cannot use (matches backend
 * `personal::lock::engine_refusal`: Antigravity and Codex are refused; API
 * models and Claude Code are allowed).
 */
export function lockedBotEngine(...hints: (string | null | undefined)[]): LockedBotRestrictedEngine | null {
  const engine = externalEngine(...hints);
  if (engine === 'antigravity' || engine === 'codex') return engine;
  const joined = hints.filter(Boolean).join(' ').toLowerCase();
  if (/(^|[\s/])agy\//.test(joined)) return 'antigravity';
  return null;
}

/** Human-readable name for an engine refused by a locked personal bot. */
export function lockedBotEngineLabel(engine: LockedBotRestrictedEngine): string {
  return engine === 'antigravity' ? 'Antigravity' : 'Codex';
}

/** Short reason why `model` is disabled for a locked personal bot, or null if allowed. */
export function lockedBotDisabledReason(model: Pick<ModelInfo, 'id' | 'provider'>): string | null {
  return lockedBotEngine(model.provider, model.id) ? LOCKED_BOT_MODEL_REASON : null;
}

/** Inline notice shown when a locked personal bot already has an unsupported model selected. */
export function lockedBotModelWarning(
  model: string | null | undefined,
  location: 'settings' | 'below' = 'settings',
): string | null {
  const engine = lockedBotEngine(model);
  if (!engine) return null;
  const label = lockedBotEngineLabel(engine);
  const where = location === 'below' ? 'below' : 'in Settings';
  return `This bot is locked to its folder and can't use ${label}. Pick an API model or Claude Code, or unlock it ${where}.`;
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
