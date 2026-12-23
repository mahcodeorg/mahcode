// User-defined ordering of sidebar items by id (bots, workspaces).

export interface OrderMove {
  id: string;
  targetId: string;
  place: 'before' | 'after';
}

/** `ids` with one move applied; unchanged when either id is missing. */
export function applyMove(ids: readonly string[], { id, targetId, place }: OrderMove): string[] {
  if (id === targetId || !ids.includes(id) || !ids.includes(targetId)) return [...ids];
  const rest = ids.filter((other) => other !== id);
  rest.splice(rest.indexOf(targetId) + (place === 'after' ? 1 : 0), 0, id);
  return rest;
}

/** The move that swaps `id` with its visible neighbour, or null at the end of the list. */
export function stepMove(visible: readonly string[], id: string, delta: -1 | 1): OrderMove | null {
  const index = visible.indexOf(id);
  const targetId = index < 0 ? undefined : visible[index + delta];
  return targetId === undefined ? null : { id, targetId, place: delta < 0 ? 'before' : 'after' };
}

/**
 * The complete order: the saved ids, then the `known` ids it does not list (in
 * the order given). Saved ids this client does not know are kept, so another
 * device's newer item does not lose its place; over `max` they go first.
 */
export function fullOrder(saved: readonly string[], known: readonly string[], max: number): string[] {
  const listed = new Set(saved);
  const all = [...saved, ...known.filter((id) => !listed.has(id))];
  let excess = all.length - max;
  if (excess <= 0) return all;
  const live = new Set(known);
  return all.filter((id) => live.has(id) || excess-- <= 0).slice(0, max);
}

/** `items` sorted by their place in `order`; unlisted items keep their given order at the end. */
export function sortByOrder<T>(items: readonly T[], order: readonly string[], idOf: (item: T) => string): T[] {
  const rank = new Map(order.map((id, index) => [id, index]));
  const at = (item: T) => rank.get(idOf(item)) ?? order.length;
  return [...items].sort((a, b) => at(a) - at(b));
}
