import type { ModelInfo } from '../api/types';
import { parseModelEffort, scoreModelMatch } from './models';

/** Groups models by provider; with a query, keeps only matches ranked best-first. */
export function groupModels(models: ModelInfo[], query: string): [string, ModelInfo[]][] {
  const trimmed = query.trim();
  if (!trimmed) {
    const groups = new Map<string, ModelInfo[]>();
    for (const model of models) {
      const key = model.provider || 'other';
      const list = groups.get(key);
      if (list) list.push(model);
      else groups.set(key, [model]);
    }
    return [...groups.entries()].sort(([a], [b]) => a.localeCompare(b));
  }

  const scored = new Map<string, { model: ModelInfo; score: number }[]>();
  for (const model of models) {
    const score = scoreModelMatch(model, trimmed);
    if (score <= 0) continue;
    const key = model.provider || 'other';
    const list = scored.get(key);
    if (list) list.push({ model, score });
    else scored.set(key, [{ model, score }]);
  }

  return [...scored.entries()]
    .map(([provider, items]) => {
      items.sort((a, b) => b.score - a.score || a.model.name.localeCompare(b.model.name));
      return { provider, top: items[0]?.score ?? 0, models: items.map((i) => i.model) };
    })
    .sort((a, b) => b.top - a.top || a.provider.localeCompare(b.provider))
    .map(({ provider, models: list }) => [provider, list]);
}


/** Splits a provider group into top (primary) models and older/pinned (secondary) ones. */
export function splitModelTiers(models: ModelInfo[]): { primary: ModelInfo[]; secondary: ModelInfo[] } {
  const primary: ModelInfo[] = [];
  const secondary: ModelInfo[] = [];
  for (const model of models) (model.secondary ? secondary : primary).push(model);
  return { primary, secondary };
}

/** True when `modelId` is the current `value`, comparing base ids so effort variants match. */
export function isSameBaseModel(value: string | null, modelId: string): boolean {
  if (!value) return false;
  if (modelId === value) return true;
  const currentBase = parseModelEffort(value).baseId;
  const targetBase = parseModelEffort(modelId).baseId;
  return Boolean(currentBase && targetBase && currentBase === targetBase);
}

export type NavItem =
  | { kind: 'model'; model: ModelInfo; provider: string; nested?: boolean }
  | { kind: 'more'; provider: string; models: ModelInfo[] };

/**
 * Flattens groups into keyboard-navigable rows. With an empty query each group shows
 * only primary models plus a trailing "More models" row; `inlineOpen` names the group
 * whose secondary list is expanded inline (accordion fallback when no flyout fits).
 */
export function buildNavItems(groups: [string, ModelInfo[]][], query: string, inlineOpen: string | null = null): NavItem[] {
  const items: NavItem[] = [];
  const searching = query.trim().length > 0;
  for (const [provider, list] of groups) {
    if (searching) {
      for (const model of list) items.push({ kind: 'model', model, provider });
      continue;
    }
    const { primary, secondary } = splitModelTiers(list);
    for (const model of primary) items.push({ kind: 'model', model, provider });
    if (secondary.length === 0) continue;
    items.push({ kind: 'more', provider, models: secondary });
    if (inlineOpen === provider) {
      for (const model of secondary) items.push({ kind: 'model', model, provider, nested: true });
    }
  }
  return items;
}

export interface NavState {
  activeIndex: number;
  /** Provider whose secondary list is open (flyout or inline), or null. */
  open: string | null;
  flyoutIndex: number;
}

export type NavResult = { state: NavState; handled: boolean; choose?: string };

function cycle(index: number, length: number, dir: 1 | -1): number {
  if (length === 0) return -1;
  if (index < 0) return dir === 1 ? 0 : length - 1;
  return (index + dir + length) % length;
}

/** Pure keyboard reducer for the picker list + "More models" flyout. */
export function navKey(state: NavState, key: string, items: NavItem[], inline: boolean): NavResult {
  const active = items[state.activeIndex];
  const flyoutItem = !inline && state.open ? items.find((i) => i.kind === 'more' && i.provider === state.open) : undefined;
  if (flyoutItem && flyoutItem.kind === 'more') {
    const moreIndex = items.indexOf(flyoutItem);
    const n = flyoutItem.models.length;
    switch (key) {
      case 'ArrowDown':
        return { state: { ...state, flyoutIndex: cycle(state.flyoutIndex, n, 1) }, handled: true };
      case 'ArrowUp':
        return { state: { ...state, flyoutIndex: cycle(state.flyoutIndex, n, -1) }, handled: true };
      case 'Enter': {
        const picked = flyoutItem.models[state.flyoutIndex];
        return { state, handled: true, choose: picked?.id };
      }
      case 'ArrowLeft':
      case 'Escape':
        return { state: { activeIndex: moreIndex, open: null, flyoutIndex: -1 }, handled: true };
      case 'ArrowRight':
        return { state, handled: true };
      default:
        return { state, handled: false };
    }
  }
  switch (key) {
    case 'ArrowDown':
    case 'ArrowUp':
      if (items.length === 0) return { state, handled: true };
      return { state: { ...state, activeIndex: cycle(state.activeIndex, items.length, key === 'ArrowDown' ? 1 : -1) }, handled: true };
    case 'ArrowRight':
    case 'Enter':
      if (active?.kind === 'more') {
        if (inline && state.open === active.provider) {
          return key === 'Enter' ? { state: { ...state, open: null }, handled: true } : { state, handled: true };
        }
        return { state: { ...state, open: active.provider, flyoutIndex: inline ? -1 : 0 }, handled: true };
      }
      if (key === 'Enter' && active?.kind === 'model') return { state, handled: true, choose: active.model.id };
      return { state, handled: false };
    case 'ArrowLeft':
      if (inline && active?.kind === 'model' && active.nested) {
        const moreIndex = items.findIndex((i) => i.kind === 'more' && i.provider === active.provider);
        return { state: { activeIndex: moreIndex, open: null, flyoutIndex: -1 }, handled: true };
      }
      if (inline && active?.kind === 'more' && state.open === active.provider) {
        return { state: { ...state, open: null }, handled: true };
      }
      return { state, handled: false };
    default:
      return { state, handled: false };
  }
}

export type FlyoutPlacement = { mode: 'right' | 'left'; left: number; top: number; maxHeight: number } | { mode: 'inline' };

const GAP = 4;
const MARGIN = 8;

/** Places the flyout beside the picker panel, top-aligned with the More row; inline when neither side fits. */
export function placeFlyout(
  panel: { left: number; right: number },
  row: { top: number },
  viewport: { width: number; height: number },
  size: { width: number; height: number },
  minDesktopWidth = 640,
): FlyoutPlacement {
  if (viewport.width < minDesktopWidth) return { mode: 'inline' };
  const maxHeight = Math.max(0, viewport.height - MARGIN * 2);
  const height = Math.min(size.height, maxHeight);
  const top = Math.max(MARGIN, Math.min(row.top, viewport.height - MARGIN - height));
  const rightLeft = panel.right + GAP;
  if (rightLeft + size.width <= viewport.width - MARGIN) return { mode: 'right', left: rightLeft, top, maxHeight };
  const leftLeft = panel.left - GAP - size.width;
  if (leftLeft >= MARGIN) return { mode: 'left', left: leftLeft, top, maxHeight };
  return { mode: 'inline' };
}
