// Records live events of a session's descendants (subagent child sessions).
//
// The daemon routes every descendant's events to a socket subscribed to the
// parent, but a running child's transcript is only persisted when it
// finishes. Keeping the events lets the read-only child overlay show the
// child's full live transcript even when it is opened mid-run.

import type { ServerMessage, SystemEvent } from '../api/types';
import { eventSessionId } from './reducer';

/** Per-child cap; oldest events are dropped first. */
export const CHILD_EVENT_CAP = 20_000;

export class ChildEventLog {
  private readonly events = new Map<string, SystemEvent[]>();

  constructor(
    private readonly rootSessionId: string,
    private readonly cap = CHILD_EVENT_CAP,
  ) {}

  record(message: ServerMessage): void {
    if (message.kind !== 'event') return;
    const event = message as SystemEvent;
    const sessionId = eventSessionId(event);
    if (!sessionId || sessionId === this.rootSessionId) return;
    let list = this.events.get(sessionId);
    if (!list) {
      list = [];
      this.events.set(sessionId, list);
    }
    list.push(event);
    if (list.length > this.cap) list.splice(0, list.length - this.cap);
  }

  /** Snapshot of the events recorded for `sessionId`, oldest first. */
  eventsFor(sessionId: string): SystemEvent[] {
    return [...(this.events.get(sessionId) ?? [])];
  }
}
