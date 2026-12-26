// Follows the reply being streamed without going through React: text chunks
// notify only their own item (see `sessionStore.ts`), so whoever wants to know
// that a reply is growing subscribes to that one item here.

import type { SessionStore } from './sessionStore';
import type { AssistantItem } from './state';

export type ReplySource = Pick<SessionStore, 'getState' | 'subscribeCoarse' | 'subscribeItem'>;

/** Longest pause between chunks that still counts as one stretch of talking. */
export const REPLY_QUIET_MS = 450;

function streamingReply(source: ReplySource): AssistantItem | null {
  const { items, pendingIndex } = source.getState();
  const item = pendingIndex === null ? undefined : items[pendingIndex];
  return item?.kind === 'assistant' && item.streaming ? item : null;
}

/**
 * Calls `onTalking(true)` when the streamed reply's text grows and `false` when
 * it pauses, ends or is stopped. Only changes are reported. Returns the stop.
 */
export function watchReply(source: ReplySource, onTalking: (talking: boolean) => void): () => void {
  let key: string | null = null;
  let length = 0;
  let talking = false;
  let quiet: ReturnType<typeof setTimeout> | undefined;
  let leaveItem = () => {};

  const say = (next: boolean) => {
    if (next === talking) return;
    talking = next;
    onTalking(next);
  };
  const hush = () => {
    clearTimeout(quiet);
    say(false);
  };

  const check = () => {
    const reply = streamingReply(source);
    if ((reply?.key ?? null) !== key) {
      // Text already there (history, or a reply joined halfway) is not growth.
      leaveItem();
      key = reply?.key ?? null;
      length = reply?.content.length ?? 0;
      leaveItem = reply ? source.subscribeItem(reply.key, check) : () => {};
      if (!reply) hush();
    } else if (reply && reply.content.length > length) {
      length = reply.content.length;
      clearTimeout(quiet);
      quiet = setTimeout(() => say(false), REPLY_QUIET_MS);
      say(true);
    } else if (reply && reply.content.length < length) {
      // A retried request starts the text over.
      length = reply.content.length;
      hush();
    }
  };

  const leaveStore = source.subscribeCoarse(check);
  check();
  return () => {
    leaveStore();
    leaveItem();
    hush();
  };
}
