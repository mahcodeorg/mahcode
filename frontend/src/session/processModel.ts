// Background processes of one session: pure state transitions and display
// helpers for `useSessionProcesses`, the overview section, the log viewer and
// the activity line. See docs/background-processes.md.

import type { BackgroundProcess, ServerMessage, SystemEvent } from '../api/types';
import { formatDuration } from '../lib/format';

export interface ProcessState {
  /** Running first, then newest first. */
  list: BackgroundProcess[];
  /** Latest ≤ 4 KB output tail per process id (replaced on every event). */
  tails: Record<string, string>;
}

export const EMPTY_PROCESSES: ProcessState = { list: [], tails: {} };

/** Rows shown before "See all". */
export const PROCESS_ROW_LIMIT = 5;

const time = (iso: string | null | undefined): number => {
  const t = iso ? Date.parse(iso) : NaN;
  return Number.isNaN(t) ? 0 : t;
};

export const isRunning = (p: BackgroundProcess): boolean => p.status === 'running';

/** Running processes first, newest first within each group. */
export function sortProcesses(list: BackgroundProcess[]): BackgroundProcess[] {
  return [...list].sort((a, b) => Number(isRunning(b)) - Number(isRunning(a)) || time(b.started_at) - time(a.started_at));
}

/** A finished record never goes back to running (an older snapshot racing a finish event). */
function newer(prev: BackgroundProcess | undefined, next: BackgroundProcess): BackgroundProcess {
  if (prev && !isRunning(prev) && isRunning(next)) return prev;
  return next;
}

/** Inserts or replaces one record. */
export function upsertProcess(state: ProcessState, process: BackgroundProcess): ProcessState {
  const prev = state.list.find((p) => p.id === process.id);
  const merged = newer(prev, process);
  if (merged === prev) return state;
  return { ...state, list: sortProcesses([...state.list.filter((p) => p.id !== process.id), merged]) };
}

/**
 * Merges a fresh `GET /processes` snapshot: server records win unless the
 * client already saw the process finish; records only known from live events
 * (started after the snapshot was taken) are kept.
 */
export function mergeSnapshot(state: ProcessState, snapshot: BackgroundProcess[], requestedAt?: number): ProcessState {
  const listed = new Set(snapshot.map((p) => p.id));
  // A running record the snapshot omits that started before the request is
  // stale (its finish was missed while disconnected): drop it.
  const kept = state.list.filter(
    (p) => listed.has(p.id) || requestedAt === undefined || !isRunning(p) || time(p.started_at) >= requestedAt,
  );
  const byId = new Map(kept.map((p) => [p.id, p]));
  for (const record of snapshot) byId.set(record.id, newer(byId.get(record.id), record));
  return { ...state, list: sortProcesses([...byId.values()]) };
}

/** Applies one socket message; returns `state` unchanged for anything unrelated. */
export function applyProcessMessage(state: ProcessState, message: ServerMessage, sessionId: string): ProcessState {
  if (message.kind !== 'event') return state;
  const event = message as SystemEvent;
  switch (event.type) {
    case 'process_started':
    case 'process_finished':
      if (event.session_id !== sessionId || event.process.session_id !== sessionId) return state;
      return upsertProcess(state, event.process);
    case 'process_output':
      if (event.session_id !== sessionId || state.tails[event.process_id] === event.tail) return state;
      return { ...state, tails: { ...state.tails, [event.process_id]: event.tail } };
    default:
      return state;
  }
}

/** Running processes, newest first. */
export function runningProcesses(list: BackgroundProcess[]): BackgroundProcess[] {
  return sortProcesses(list.filter(isRunning));
}

/** Rows visible in the overview: running first then newest, capped unless expanded. */
export function processListView(list: BackgroundProcess[], expanded: boolean, limit = PROCESS_ROW_LIMIT) {
  const ordered = sortProcesses(list);
  return {
    rows: expanded ? ordered : ordered.slice(0, limit),
    total: ordered.length,
    running: ordered.filter(isRunning).length,
    hasMore: ordered.length > limit,
  };
}

/** Wall time so far (running) or total run time (finished); null without a start time. */
export function processElapsedMs(p: BackgroundProcess, now: number): number | null {
  const start = time(p.started_at);
  if (!start) return null;
  const end = isRunning(p) ? now : time(p.ended_at);
  return end ? Math.max(0, end - start) : null;
}

/** Short right-hand meta: `6m 12s` while running, `exit 1 · 41s`, `killed · 41s`, `lost`. */
export function processMeta(p: BackgroundProcess, now: number): string {
  const ms = processElapsedMs(p, now);
  const elapsed = ms === null ? null : formatDuration(ms);
  if (isRunning(p)) return elapsed ?? 'running';
  const head = p.status === 'exited' ? `exit ${p.exit_code ?? '?'}` : p.status;
  return elapsed && p.status !== 'lost' ? `${head} · ${elapsed}` : head;
}

export type ProcessTone = 'running' | 'success' | 'failed' | 'lost';

export function processTone(p: BackgroundProcess): ProcessTone {
  if (p.status === 'running') return 'running';
  if (p.status === 'lost') return 'lost';
  return p.status === 'exited' && p.exit_code === 0 ? 'success' : 'failed';
}

/** Human status line: `Running`, `Exited 0`, `Exited 1`, `Killed`, `Lost`. */
export function processStatusText(p: BackgroundProcess): string {
  if (p.status === 'exited') return `Exited ${p.exit_code ?? '?'}`;
  return p.status[0]!.toUpperCase() + p.status.slice(1);
}

// CSI (`ESC [ … final`), OSC (`ESC ] … BEL|ST`) and two-byte escapes.
// eslint-disable-next-line no-control-regex
const ANSI = /\x1b\[[0-?]*[ -/]*[@-~]|\x1b\][^\x07\x1b]*(?:\x07|\x1b\\)|\x1b[@-Z\\-_]/g;

/** Strips ANSI escapes and resolves `\r` overwrites (progress bars) to what a terminal would show. */
export function cleanLog(text: string): string {
  return text
    .replace(ANSI, '')
    .split('\n')
    .map((line) => {
      const parts = line.replace(/\r+$/, '').split('\r');
      return parts[parts.length - 1]!;
    })
    .join('\n');
}

/** Last non-empty log line, cleaned, for the muted second row. */
export function lastLogLine(text: string | undefined, max = 160): string {
  if (!text) return '';
  const lines = cleanLog(text).split('\n');
  for (let i = lines.length - 1; i >= 0; i -= 1) {
    const line = lines[i]!.trim();
    if (line) return line.length > max ? `${line.slice(0, max - 1)}…` : line;
  }
  return '';
}

/** First line of the command, as shown in rows. */
export function commandLabel(command: string): string {
  const first = command.split('\n', 1)[0]!.trim();
  return first || command.trim();
}
