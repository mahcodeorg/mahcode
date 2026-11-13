// Background health probes for the servers that are *not* currently open, so
// their tabs can show a live-ish status dot.
//
// Rules (see store/authState.ts for why they matter):
// - at most one probe per server per `intervalMs` (default 30 s), and never
//   two in flight for the same server;
// - nothing runs while the window is hidden; becoming visible probes whatever
//   is overdue right away;
// - a server whose token was rejected or that throttled us (401/429, tracked in
//   the auth store) is never probed again until that state clears.

import type { ProbeResult } from '../components/layout/sidebar/serverTabModel';

export const PROBE_INTERVAL_MS = 30_000;

export interface ProbeSchedulerDeps {
  probe: (id: string) => Promise<ProbeResult>;
  onResult: (id: string, result: ProbeResult) => void;
  /** True while the auth store blocks talking to this server. */
  isBlocked: (id: string) => boolean;
  now?: () => number;
  setTimer?: (fn: () => void, ms: number) => unknown;
  clearTimer?: (handle: unknown) => void;
  intervalMs?: number;
}

export class ProbeScheduler {
  private targets: string[] = [];
  private readonly last = new Map<string, number>();
  private readonly inFlight = new Set<string>();
  private hidden = false;
  private running = false;
  private timer: unknown = null;
  private readonly interval: number;
  private readonly now: () => number;
  private readonly setTimer: (fn: () => void, ms: number) => unknown;
  private readonly clearTimer: (handle: unknown) => void;

  constructor(private readonly deps: ProbeSchedulerDeps) {
    this.interval = deps.intervalMs ?? PROBE_INTERVAL_MS;
    this.now = deps.now ?? Date.now;
    this.setTimer = deps.setTimer ?? ((fn, ms) => setTimeout(fn, ms));
    this.clearTimer = deps.clearTimer ?? ((handle) => clearTimeout(handle as ReturnType<typeof setTimeout>));
  }

  /** Servers to watch (the non-active, probeable ones). New ids are probed at once. */
  setTargets(ids: readonly string[]): void {
    this.targets = [...ids];
    if (this.running) this.tick();
  }

  setHidden(hidden: boolean): void {
    if (this.hidden === hidden) return;
    this.hidden = hidden;
    if (!this.running) return;
    if (hidden) this.cancelTimer();
    else this.tick();
  }

  start(): void {
    if (this.running) return;
    this.running = true;
    this.tick();
  }

  stop(): void {
    this.running = false;
    this.cancelTimer();
  }

  /** Probe every due target, then re-arm the timer. Public for tests. */
  tick(): void {
    this.cancelTimer();
    if (!this.running || this.hidden) return;
    const now = this.now();
    for (const id of this.targets) {
      if (this.inFlight.has(id) || this.deps.isBlocked(id)) continue;
      const last = this.last.get(id);
      if (last !== undefined && now - last < this.interval) continue;
      this.last.set(id, now);
      this.inFlight.add(id);
      this.deps
        .probe(id)
        .catch((): ProbeResult => 'unreachable')
        .then((result) => {
          this.inFlight.delete(id);
          if (this.running) this.deps.onResult(id, result);
        });
    }
    if (this.targets.length > 0) this.timer = this.setTimer(() => this.tick(), this.interval);
  }

  private cancelTimer(): void {
    if (this.timer !== null) this.clearTimer(this.timer);
    this.timer = null;
  }
}
