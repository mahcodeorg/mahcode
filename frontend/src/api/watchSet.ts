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

  /** Current watched session ids, capped at `WATCH_MAX_SESSIONS`. */
  snapshot(): string[] {
    return Array.from(this.counts.keys()).slice(0, WATCH_MAX_SESSIONS);
  }

  get hasActive(): boolean {
    return this.counts.size > 0;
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
