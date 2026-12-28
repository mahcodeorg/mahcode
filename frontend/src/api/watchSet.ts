// Ref-counted, debounced session watch set for multi-pane WebSocket sockets (§4.4).

import { WATCH_DEBOUNCE_MS, WATCH_MAX_SESSIONS } from './workspaces';

export class WatchSet {
  private readonly counts = new Map<string, number>();
  private timer: ReturnType<typeof setTimeout> | null = null;
  private readonly onFlush: (sessionIds: string[]) => void;
  private readonly debounceMs: number;

  constructor(
    onFlush: (sessionIds: string[]) => void,
    debounceMs: number = WATCH_DEBOUNCE_MS,
  ) {
    this.onFlush = onFlush;
    this.debounceMs = debounceMs;
  }

  /** Increment ref count for `sessionId` and return an idempotent unwatch disposer. */
  add(sessionId: string): () => void {
    const prev = this.counts.get(sessionId) ?? 0;
    this.counts.set(sessionId, prev + 1);
    if (prev === 0) {
      this.scheduleFlush();
    }
    let released = false;
    return () => {
      if (released) return;
      released = true;
      const cur = this.counts.get(sessionId) ?? 0;
      if (cur <= 1) {
        this.counts.delete(sessionId);
        this.scheduleFlush();
      } else {
        this.counts.set(sessionId, cur - 1);
      }
    };
  }

  /**
   * Current watched session ids, capped at `WATCH_MAX_SESSIONS`. When over the
   * cap the most recently added ids win; `priorityId` (e.g. the focused
   * session) is always kept when watched.
   */
  snapshot(priorityId?: string): string[] {
    const ids = Array.from(this.counts.keys());
    if (ids.length <= WATCH_MAX_SESSIONS) return ids;
    const keep = priorityId && this.counts.has(priorityId) ? priorityId : null;
    const rest = keep ? ids.filter((id) => id !== keep) : ids;
    const kept = new Set(rest.slice(rest.length - (WATCH_MAX_SESSIONS - (keep ? 1 : 0))));
    if (keep) kept.add(keep);
    return ids.filter((id) => kept.has(id));
  }

  get hasActive(): boolean {
    return this.counts.size > 0;
  }

  /** Drop a not yet sent update that a newer command has replaced. */
  cancelPending(): void {
    if (this.timer !== null) clearTimeout(this.timer);
    this.timer = null;
  }

  /** Flush any pending debounced update immediately. */
  flushNow(): void {
    if (this.timer !== null) {
      clearTimeout(this.timer);
      this.timer = null;
    }
    this.onFlush(this.snapshot());
  }

  dispose(): void {
    if (this.timer !== null) {
      clearTimeout(this.timer);
      this.timer = null;
    }
    this.counts.clear();
  }

  private scheduleFlush(): void {
    if (this.timer !== null) return;
    this.timer = setTimeout(() => {
      this.timer = null;
      this.onFlush(this.snapshot());
    }, this.debounceMs);
  }
}
