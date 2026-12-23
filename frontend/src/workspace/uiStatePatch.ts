// Local application and coalescing of `PUT /api/ui-state` patches (§4.7).

import type { PutUiStateRequest, UiStateDocument } from '../api/uiState';
import { DEFAULT_USAGE_PREFS } from '../api/usage';

export type UiStatePatch = PutUiStateRequest['patch'];

/** Optimistically apply a patch to a document (one-level-deep merge, arrays replaced). */
export function applyUiStatePatch(doc: UiStateDocument, patch: UiStatePatch): UiStateDocument {
  const usage = patch.prefs?.usage
    ? { ...(doc.prefs.usage ?? DEFAULT_USAGE_PREFS), ...patch.prefs.usage }
    : doc.prefs.usage;
  return {
    ...doc,
    prefs: {
      sidebar: { ...doc.prefs.sidebar, ...patch.prefs?.sidebar },
      panels: { ...doc.prefs.panels, ...patch.prefs?.panels },
      ...(usage !== undefined ? { usage } : {}),
    },
    active_workspace_id:
      patch.active_workspace_id === undefined ? doc.active_workspace_id : patch.active_workspace_id,
    pinned_tabs:
      patch.pinned_tabs === undefined ? (doc.pinned_tabs ?? []) : patch.pinned_tabs,
    bot_order: patch.bot_order === undefined ? (doc.bot_order ?? []) : patch.bot_order,
  };
}

/** Combine two pending patches; keys of `next` win. */
export function mergeUiStatePatches(base: UiStatePatch | null, next: UiStatePatch): UiStatePatch {
  if (!base) return next;
  const merged: UiStatePatch = {};
  if (base.prefs || next.prefs) {
    merged.prefs = {};
    const sidebar = { ...base.prefs?.sidebar, ...next.prefs?.sidebar };
    const panels = { ...base.prefs?.panels, ...next.prefs?.panels };
    const usage = { ...base.prefs?.usage, ...next.prefs?.usage };
    if (Object.keys(sidebar).length > 0) merged.prefs.sidebar = sidebar;
    if (Object.keys(panels).length > 0) merged.prefs.panels = panels;
    if (Object.keys(usage).length > 0) merged.prefs.usage = usage;
  }
  const active = next.active_workspace_id !== undefined ? next.active_workspace_id : base.active_workspace_id;
  if (active !== undefined) merged.active_workspace_id = active;
  const pinnedTabs = next.pinned_tabs !== undefined ? next.pinned_tabs : base.pinned_tabs;
  if (pinnedTabs !== undefined) merged.pinned_tabs = pinnedTabs;
  const botOrder = next.bot_order !== undefined ? next.bot_order : base.bot_order;
  if (botOrder !== undefined) merged.bot_order = botOrder;
  return merged;
}
