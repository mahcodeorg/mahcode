// Decides when the session on screen is marked read, and keeps bot rows in step
// with their session's read state. Pure so it can be tested without React.

import type { BotView } from '../api/bots';
import type { SessionRecord } from '../api/types';

export interface ReadTracker {
  id: string | null;
  /** The user marked the open session unread: leave it that way. */
  held: boolean;
}

export const NO_SESSION: ReadTracker = { id: null, held: false };

/**
 * Opening a session always reads it. While it stays open, a finished turn reads
 * it too, but an explicit "mark as unread" holds until a newer turn finishes or
 * the user leaves. The hold lives here because a list refresh drops the
 * client-only `marked_unread` field.
 */
export function trackRead(
  previous: ReadTracker,
  session: Pick<SessionRecord, 'id' | 'unread' | 'marked_unread'> | null,
): { tracker: ReadTracker; markRead: boolean } {
  if (!session) return { tracker: NO_SESSION, markRead: false };
  const opened = previous.id !== session.id;
  const held = opened ? false : (session.marked_unread ?? previous.held);
  return { tracker: { id: session.id, held }, markRead: session.unread === true && !held };
}

/**
 * The session list is updated live (and optimistically), the bot list only by
 * re-fetching, so a bot row takes `unread` from its session when known.
 */
export function withSessionUnread(
  botsByProject: ReadonlyMap<string, BotView[]>,
  sessions: ReadonlyMap<string, Pick<SessionRecord, 'unread'>>,
): Map<string, BotView[]> {
  return new Map(
    [...botsByProject].map(([projectId, bots]) => [
      projectId,
      bots.map((bot) => {
        const unread = sessions.get(bot.session_id)?.unread;
        return unread === undefined || unread === bot.unread ? bot : { ...bot, unread };
      }),
    ]),
  );
}
