export interface SelectionState {
  selected: ReadonlySet<string>;
  anchor: string | null;
}

export const EMPTY_SELECTION: SelectionState = {
  selected: new Set(),
  anchor: null,
};

/**
 * Compute the next sidebar selection state for a session row click.
 * - Shift+click selects the inclusive range between `anchor` (or `fallbackAnchor`) and `clickedId` in `orderedIds`.
 * - Cmd/Ctrl+click toggles `clickedId` in the selection set.
 * - Returns `null` when it is a plain click (caller should clear selection and navigate normally).
 */
export function applyRowClickSelection(
  state: SelectionState,
  clickedId: string,
  orderedIds: readonly string[],
  modifiers: { shiftKey: boolean; metaKey: boolean; ctrlKey: boolean },
  fallbackAnchor: string | null,
): SelectionState | null {
  if (modifiers.shiftKey) {
    const anchor = state.anchor ?? fallbackAnchor ?? clickedId;
    const aIdx = orderedIds.indexOf(anchor);
    const bIdx = orderedIds.indexOf(clickedId);
    if (aIdx === -1 || bIdx === -1) {
      return { selected: new Set([clickedId]), anchor: clickedId };
    }
    const start = Math.min(aIdx, bIdx);
    const end = Math.max(aIdx, bIdx);
    return {
      selected: new Set(orderedIds.slice(start, end + 1)),
      anchor,
    };
  }

  if (modifiers.metaKey || modifiers.ctrlKey) {
    const next = new Set(state.selected);
    if (next.has(clickedId)) next.delete(clickedId);
    else next.add(clickedId);
    return {
      selected: next,
      anchor: clickedId,
    };
  }

  return null;
}
