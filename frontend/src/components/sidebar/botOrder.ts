import type { BotView } from '../../api/bots';

/** Creation order, the same order the daemon lists bots in. */
export function byCreation(a: BotView, b: BotView): number {
  return a.created_at - b.created_at || (a.id < b.id ? -1 : a.id > b.id ? 1 : 0);
}
