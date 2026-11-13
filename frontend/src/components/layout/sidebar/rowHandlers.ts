import type { SessionRecord } from '../../../api/types';

/** Everything a sidebar session row can do, supplied by the Workspace. */
export interface RowHandlers {
  select: (id: string) => void;
  isUnread: (session: SessionRecord) => boolean;
  markRead: (session: SessionRecord) => void;
  markUnread: (session: SessionRecord) => void;
  togglePin: (session: SessionRecord) => void;
  toggleArchive: (session: SessionRecord) => void;
  rename: (session: SessionRecord, title: string) => void;
  remove: (session: SessionRecord) => void;
  copyId: (session: SessionRecord) => void;
  copyResume: (session: SessionRecord) => void;
  /** Name of the automation that created a session, when known. */
  automationName?: (id: string) => string | undefined;
}
