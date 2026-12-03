import type { ModelInfo } from '../api/types';
import { FAVORITES_PANEL, favoriteModels, providerModels, searchModelGroups } from './modelProviders';
import { isSameBaseModel } from './modelTiers';

/** One keyboard-navigable row of the right (models) panel. */
export type PickerRow =
  | {
      kind: 'model';
      model: ModelInfo;
      /** Provider key of the row. */
      group: string;
      /** Provider heading rendered above this row (first row of a search group). */
      header?: string;
      /** Listed under the "Older versions" subsection. */
      nested?: boolean;
    }
  | { kind: 'older'; group: string; count: number; expanded: boolean };

/** Builds the right-panel rows for the current query or selected panel. */
export function buildPickerRows({
  models,
  query,
  panel,
  favoriteIds,
  olderOpen,
}: {
  models: ModelInfo[];
  query: string;
  panel: string;
  favoriteIds: readonly string[] | null;
  olderOpen: boolean;
}): PickerRow[] {
  if (query.trim()) {
    return searchModelGroups(models, query).flatMap((group) =>
      group.models.map((model, idx): PickerRow => ({ kind: 'model', model, group: group.key, header: idx === 0 ? group.label : undefined })),
    );
  }
  if (panel === FAVORITES_PANEL) {
    return favoriteModels(models, favoriteIds ?? []).map((model) => ({ kind: 'model', model, group: FAVORITES_PANEL }));
  }
  const { primary, older } = providerModels(models, panel);
  const rows: PickerRow[] = primary.map((model) => ({ kind: 'model', model, group: panel }));
  if (older.length === 0) return rows;
  rows.push({ kind: 'older', group: panel, count: older.length, expanded: olderOpen });
  if (olderOpen) for (const model of older) rows.push({ kind: 'model', model, group: panel, nested: true });
  return rows;
}

/** Index of the row holding the current value, or -1. */
export function selectedRowIndex(rows: PickerRow[], value: string | null): number {
  return rows.findIndex((row) => row.kind === 'model' && isSameBaseModel(value, row.model.id));
}

export type PickerPane = 'providers' | 'models';

export interface PickerNav {
  /** Which panel arrow keys drive (ignored while searching: always models). */
  pane: PickerPane;
  /** Active row of the models panel, -1 for none. */
  activeIndex: number;
}

export type PickerAction =
  | { type: 'choose'; id: string }
  | { type: 'toggleOlder' }
  | { type: 'panel'; key: string }
  | { type: 'clearQuery' }
  | { type: 'close' };

export interface PickerKeyResult {
  handled: boolean;
  nav: PickerNav;
  action?: PickerAction;
}

function cycle(index: number, length: number, dir: 1 | -1): number {
  if (length === 0) return -1;
  if (index < 0) return dir === 1 ? 0 : length - 1;
  return (index + dir + length) % length;
}

/**
 * Pure keyboard reducer for the two-panel picker. Focus stays in the search
 * field; the left/right panes are a virtual focus. ←/→ and Tab switch panes
 * only with an empty query (otherwise they move the caret / are absorbed).
 */
export function pickerKey(
  nav: PickerNav,
  event: { key: string; shiftKey?: boolean },
  ctx: { searching: boolean; rows: PickerRow[]; providers: string[]; panel: string },
): PickerKeyResult {
  const { key } = event;
  const unhandled: PickerKeyResult = { handled: false, nav };
  const pane: PickerPane = ctx.searching ? 'models' : nav.pane;
  const toModels = (): PickerKeyResult => ({ handled: true, nav: { pane: 'models', activeIndex: nav.activeIndex >= 0 ? nav.activeIndex : ctx.rows.length > 0 ? 0 : -1 } });
  const toProviders = (): PickerKeyResult => ({ handled: true, nav: { ...nav, pane: 'providers' } });

  switch (key) {
    case 'Escape':
      return { handled: true, nav, action: ctx.searching ? { type: 'clearQuery' } : { type: 'close' } };
    case 'ArrowDown':
    case 'ArrowUp': {
      const dir = key === 'ArrowDown' ? 1 : -1;
      if (pane === 'providers') {
        const next = ctx.providers[cycle(ctx.providers.indexOf(ctx.panel), ctx.providers.length, dir)];
        if (!next) return { handled: true, nav };
        return { handled: true, nav: { pane: 'providers', activeIndex: -1 }, action: { type: 'panel', key: next } };
      }
      return { handled: true, nav: { pane: 'models', activeIndex: cycle(nav.activeIndex, ctx.rows.length, dir) } };
    }
    case 'ArrowRight':
      if (ctx.searching) return unhandled;
      return toModels();
    case 'ArrowLeft':
      if (ctx.searching) return unhandled;
      return toProviders();
    case 'Tab':
      if (ctx.searching) return { handled: true, nav };
      return event.shiftKey || pane === 'models' ? toProviders() : toModels();
    case 'Enter': {
      if (pane === 'providers') return toModels();
      const index = nav.activeIndex < 0 && ctx.searching ? 0 : nav.activeIndex;
      const row = ctx.rows[index];
      if (!row) return { handled: true, nav };
      if (row.kind === 'older') return { handled: true, nav, action: { type: 'toggleOlder' } };
      return { handled: true, nav, action: { type: 'choose', id: row.model.id } };
    }
    default:
      return unhandled;
  }
}
