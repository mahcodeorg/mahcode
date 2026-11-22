import { describe, expect, it } from 'vitest';
import type { BackgroundProcess, ServerMessage } from '../api/types';
import {
  applyProcessMessage,
  cleanLog,
  commandLabel,
  EMPTY_PROCESSES,
  lastLogLine,
  mergeSnapshot,
  processElapsedMs,
  processListView,
  processMeta,
  processStatusText,
  processTone,
  sortProcesses,
  upsertProcess,
} from './processModel';

const T0 = Date.parse('2026-11-16T10:00:00Z');
const iso = (ms: number) => new Date(ms).toISOString();

function proc(over: Partial<BackgroundProcess> = {}): BackgroundProcess {
  return {
    id: 'bp_1',
    session_id: 's1',
    engine: 'native',
    command: 'npm run dev',
    cwd: '/repo',
    status: 'running',
    exit_code: null,
    pid: 4242,
    started_at: iso(T0),
    ended_at: null,
    log_path: '/data/processes/bp_1.log',
    killable: true,
    detached: false,
    tool_call_id: 'call_1',
    ...over,
  };
}

const event = (e: object): ServerMessage => ({ kind: 'event', ...e }) as ServerMessage;

describe('processModel ordering', () => {
  it('sorts running first, then newest first', () => {
    const a = proc({ id: 'a', status: 'exited', exit_code: 0, started_at: iso(T0 + 3000) });
    const b = proc({ id: 'b', started_at: iso(T0) });
    const c = proc({ id: 'c', started_at: iso(T0 + 1000) });
    const d = proc({ id: 'd', status: 'killed', started_at: iso(T0 + 5000) });
    expect(sortProcesses([a, b, c, d]).map((p) => p.id)).toEqual(['c', 'b', 'd', 'a']);
  });

  it('caps the overview list and counts running', () => {
    const list = Array.from({ length: 7 }, (_, i) => proc({ id: `p${i}`, started_at: iso(T0 + i), status: i < 2 ? 'running' : 'exited', exit_code: 0 }));
    const view = processListView(list, false);
    expect(view.rows).toHaveLength(5);
    expect(view.rows.map((p) => p.id).slice(0, 2)).toEqual(['p1', 'p0']);
    expect(view).toMatchObject({ total: 7, running: 2, hasMore: true });
    expect(processListView(list, true).rows).toHaveLength(7);
  });
});

describe('processModel events', () => {
  it('adds started processes, replaces tails and applies the final record', () => {
    let state = applyProcessMessage(EMPTY_PROCESSES, event({ type: 'process_started', session_id: 's1', process: proc() }), 's1');
    expect(state.list.map((p) => p.id)).toEqual(['bp_1']);
    state = applyProcessMessage(state, event({ type: 'process_output', session_id: 's1', process_id: 'bp_1', tail: 'one\n' }), 's1');
    state = applyProcessMessage(state, event({ type: 'process_output', session_id: 's1', process_id: 'bp_1', tail: 'two\n' }), 's1');
    expect(state.tails.bp_1).toBe('two\n');
    state = applyProcessMessage(
      state,
      event({ type: 'process_finished', session_id: 's1', process: proc({ status: 'exited', exit_code: 1, ended_at: iso(T0 + 41_000) }) }),
      's1',
    );
    expect(state.list).toHaveLength(1);
    expect(state.list[0]!.status).toBe('exited');
  });

  it('ignores other sessions and unrelated messages without changing identity', () => {
    const state = upsertProcess(EMPTY_PROCESSES, proc());
    expect(applyProcessMessage(state, event({ type: 'process_started', session_id: 's2', process: proc({ id: 'x', session_id: 's2' }) }), 's1')).toBe(state);
    expect(applyProcessMessage(state, event({ type: 'process_output', session_id: 's2', process_id: 'bp_1', tail: 'x' }), 's1')).toBe(state);
    expect(applyProcessMessage(state, { kind: 'pong' }, 's1')).toBe(state);
    expect(applyProcessMessage(state, event({ type: 'session_idle', session_id: 's1' }), 's1')).toBe(state);
  });

  it('never lets a stale running snapshot undo a finish', () => {
    const finished = proc({ status: 'exited', exit_code: 0, ended_at: iso(T0 + 1000) });
    let state = upsertProcess(EMPTY_PROCESSES, finished);
    state = mergeSnapshot(state, [proc(), proc({ id: 'bp_2', started_at: iso(T0 + 2000) })]);
    expect(state.list.find((p) => p.id === 'bp_1')!.status).toBe('exited');
    expect(state.list.map((p) => p.id)).toEqual(['bp_2', 'bp_1']);
    expect(upsertProcess(state, proc())).toBe(state);
  });

  it('keeps event-only processes when a snapshot misses them', () => {
    const state = upsertProcess(EMPTY_PROCESSES, proc({ id: 'late' }));
    expect(mergeSnapshot(state, [proc()]).list.map((p) => p.id).sort()).toEqual(['bp_1', 'late']);
  });
});

describe('processModel formatting', () => {
  it('formats elapsed and exit meta', () => {
    expect(processMeta(proc(), T0 + 372_000)).toBe('6m 12s');
    const exited = proc({ status: 'exited', exit_code: 2, ended_at: iso(T0 + 41_000) });
    expect(processMeta(exited, T0 + 999_999)).toBe('exit 2 · 41s');
    expect(processElapsedMs(exited, 0)).toBe(41_000);
    expect(processMeta(proc({ status: 'killed', ended_at: iso(T0 + 5000) }), 0)).toBe('killed · 5s');
    expect(processMeta(proc({ status: 'lost' }), T0)).toBe('lost');
    expect(processElapsedMs(proc({ started_at: 'nope' }), T0)).toBeNull();
  });

  it('maps tones and status text', () => {
    expect(processTone(proc())).toBe('running');
    expect(processTone(proc({ status: 'exited', exit_code: 0 }))).toBe('success');
    expect(processTone(proc({ status: 'exited', exit_code: 1 }))).toBe('failed');
    expect(processTone(proc({ status: 'killed' }))).toBe('failed');
    expect(processTone(proc({ status: 'lost' }))).toBe('lost');
    expect(processStatusText(proc({ status: 'exited', exit_code: 0 }))).toBe('Exited 0');
    expect(processStatusText(proc({ status: 'killed' }))).toBe('Killed');
  });

  it('strips ANSI codes and resolves carriage-return progress bars', () => {
    expect(cleanLog('\x1b[32mok\x1b[0m done')).toBe('ok done');
    expect(cleanLog('\x1b]0;title\x07x')).toBe('x');
    expect(cleanLog('10%\r50%\r100%\nnext\r\n')).toBe('100%\nnext\n');
    expect(lastLogLine('Compiling a\n\x1b[1mFinished\x1b[0m in 2s\n\n  \n')).toBe('Finished in 2s');
    expect(lastLogLine('[==   ] 10%\r[=====] 100%')).toBe('[=====] 100%');
    expect(lastLogLine(undefined)).toBe('');
    expect(lastLogLine('x'.repeat(300), 10)).toBe(`${'x'.repeat(9)}…`);
  });

  it('labels multi-line commands by their first line', () => {
    expect(commandLabel('cd app &&\nnpm test')).toBe('cd app &&');
    expect(commandLabel('  cargo build  ')).toBe('cargo build');
  });
});

describe('mergeSnapshot with request time', () => {
  it('drops running records the snapshot omits that started before the request', async () => {
    const { mergeSnapshot: merge, upsertProcess: up, EMPTY_PROCESSES: empty } = await import('./processModel');
    const base = { session_id: 's1', engine: 'native', command: 'x', cwd: null, exit_code: null, pid: 1, ended_at: null, log_path: '', killable: true, detached: false, tool_call_id: null } as const;
    let state = up(empty, { ...base, id: 'old', status: 'running', started_at: '2026-01-01T00:00:00Z' } as never);
    state = up(state, { ...base, id: 'new', status: 'running', started_at: '2026-01-01T00:10:00Z' } as never);
    const next = merge(state, [], Date.parse('2026-01-01T00:05:00Z'));
    expect(next.list.map((p) => p.id)).toEqual(['new']);
  });
});
