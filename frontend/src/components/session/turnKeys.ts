import { turnExpandKey, type Turn } from '../../session/turns';

/**
 * React keys that survive paging. A leading turn without its user message is
 * named after its oldest loaded item, which changes with every older page and
 * would remount everything on screen; it keeps the name it was first shown under.
 */
export function stableTurnKeys(turns: readonly Turn[], previous: ReadonlyMap<string, string>) {
  const known = new Map<string, string>();
  const used = new Set<string>();
  const keys = turns.map((turn) => {
    const tail = turnExpandKey(turn);
    let key = previous.get(turn.id) ?? previous.get(tail) ?? turn.id;
    if (used.has(key)) key = turn.id;
    used.add(key);
    known.set(turn.id, key);
    known.set(tail, key);
    return key;
  });
  return { keys, known };
}
