// Running background processes across the sessions of one daemon, kept as a
// set of ids so duplicate events and re-seeds are idempotent.

import type { BackgroundProcess } from '../api/types';

export type RunningProcessIds = ReadonlySet<string>;

export function seedProcesses(current: RunningProcessIds, list: readonly BackgroundProcess[]): RunningProcessIds {
  const next = new Set(current);
  for (const p of list) {
    if (p.status === 'running') next.add(p.id);
    else next.delete(p.id);
  }
  return next;
}

export function applyProcessEvent(current: RunningProcessIds, event: { type?: string; process?: BackgroundProcess }): RunningProcessIds {
  const process = event.process;
  if (!process) return current;
  if (event.type === 'process_started' || event.type === 'process_finished') return seedProcesses(current, [process]);
  return current;
}
