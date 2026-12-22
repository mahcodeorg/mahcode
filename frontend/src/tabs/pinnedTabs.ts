// Pure helpers for the global, server-synced pinned tabs list.
// Supports both session tabs and extensible built-in panel/view tabs
// (e.g. `memories`, `automations`).

import { PINNED_TABS_MAX_ITEMS, type PinnedTabItem, type TabKind } from '../api/uiState';
import type { SessionRecord } from '../api/types';

export const PINNED_TAB_DRAG_TYPE = 'application/x-mahcode-pinned-tab-id';
export const SESSION_DRAG_TYPE = 'application/x-mahcode-session-id';
export const BOT_DRAG_TYPE = 'application/x-mahcode-bot-id';

export function pinnedTabKey(kind: TabKind, ref: string): string {
  return `${kind}:${ref}`;
}

export function findPinnedTab(
  list: readonly PinnedTabItem[],
  kind: TabKind,
  ref: string,
): PinnedTabItem | undefined {
  return list.find((item) => item.kind === kind && item.ref === ref);
}

export function isTabPinned(
  list: readonly PinnedTabItem[],
  kind: TabKind,
  ref: string,
): boolean {
  return findPinnedTab(list, kind, ref) !== undefined;
}

/**
 * Create a stable `PinnedTabItem` for a session record.
 * Uses a deterministic id (`pin:session:<sessionId>`) so pinning from multiple
 * devices stays clean and idempotent.
 */
export function createSessionPinnedTab(session: SessionRecord): PinnedTabItem {
  const title = session.title?.trim() || session.agent || 'Untitled session';
  return {
    id: `pin:session:${session.id}`,
    kind: 'session',
    ref: session.id,
    title,
    ...(session.workspace_id ? { workspace_id: session.workspace_id } : {}),
    ...(session.project_id ? { project_id: session.project_id } : {}),
  };
}

/** Create a `PinnedTabItem` for any extensible tab kind (e.g. `memories`, `automations`). */
export function createViewPinnedTab(kind: TabKind, ref: string, title?: string): PinnedTabItem {
  return {
    id: `pin:${kind}:${ref}`,
    kind,
    ref,
    ...(title ? { title } : {}),
  };
}

/**
 * Pin an item into the ordered list at an optional `index` (default: end).
 * If `(kind, ref)` is already pinned: moves it to `index` when provided, else returns `list`.
 */
export function pinTab(
  list: readonly PinnedTabItem[],
  item: PinnedTabItem,
  index?: number,
): PinnedTabItem[] {
  const existingIdx = list.findIndex((t) => t.kind === item.kind && t.ref === item.ref);
  if (existingIdx !== -1) {
    if (index === undefined) return list as PinnedTabItem[];
    return reorderPinnedTab(list, list[existingIdx]!.id, index);
  }
  if (list.length >= PINNED_TABS_MAX_ITEMS) return list as PinnedTabItem[];
  const insertAt =
    index === undefined ? list.length : Math.max(0, Math.min(index, list.length));
  return [...list.slice(0, insertAt), item, ...list.slice(insertAt)];
}

/** Remove a pinned tab by id. */
export function unpinTab(list: readonly PinnedTabItem[], id: string): PinnedTabItem[] {
  const next = list.filter((t) => t.id !== id);
  return next.length === list.length ? (list as PinnedTabItem[]) : next;
}

/** Remove any pinned tab referencing a deleted session. */
export function removePinnedSession(
  list: readonly PinnedTabItem[],
  sessionId: string,
): PinnedTabItem[] {
  const next = list.filter((t) => !(t.kind === 'session' && t.ref === sessionId));
  return next.length === list.length ? (list as PinnedTabItem[]) : next;
}

/** Move a pinned tab (`id`) to `targetIndex` in the list. */
export function reorderPinnedTab(
  list: readonly PinnedTabItem[],
  id: string,
  targetIndex: number,
): PinnedTabItem[] {
  const from = list.findIndex((t) => t.id === id);
  if (from === -1) return list as PinnedTabItem[];
  const item = list[from]!;
  const without = [...list.slice(0, from), ...list.slice(from + 1)];
  const insertAt = Math.max(0, Math.min(targetIndex, without.length));
  const next = [...without.slice(0, insertAt), item, ...without.slice(insertAt)];
  if (next.every((t, i) => t.id === list[i]?.id)) return list as PinnedTabItem[];
  return next;
}

/** Human-readable fallback label for non-session tab kinds. */
export function tabKindLabel(kind: TabKind): string {
  switch (kind) {
    case 'memories':
      return 'Memories';
    case 'automations':
      return 'Automations';
    case 'terminal':
      return 'Terminal';
    case 'diff':
      return 'Diff';
    case 'file':
      return 'File';
    default:
      return 'Session';
  }
}
