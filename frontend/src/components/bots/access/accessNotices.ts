// The transcript shows the daemon's "the owner answered" message as the
// request's card.

import { createContext } from 'react';
import type { AccessRequest } from '../../../api/access';
import type { AccessBot } from './AccessCard';

export interface AccessNotices {
  bot: AccessBot;
  /** By the id of the message that told the bot. */
  byMessage: ReadonlyMap<string, AccessRequest>;
}

export const AccessNoticesContext = createContext<AccessNotices | null>(null);
