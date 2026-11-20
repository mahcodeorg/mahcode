import { describe, expect, it, vi } from 'vitest';
import type { ApiClient } from '../api/http';
import {
  createTerminal,
  deleteTerminal,
  isTerminalExited,
  listTerminals,
  openTerminalSocket,
  renameTerminal,
  terminalExitCode,
  type TerminalRecord,
} from '../api/terminals';
import type { Transport, VirtualSocket } from '../api/transport';
import {
  isTerminalToggleShortcut,
  removeTerminalAndSelect,
  resolveActiveTerminalId,
  terminalSummonIndex,
  upsertTerminal,
} from './useProjectTerminals';

const makeTerminal = (id: string, overrides: Partial<TerminalRecord> = {}): TerminalRecord => ({
  id,
  project_id: 'proj-1',
  title: `Terminal ${id}`,
  cwd: '/tmp/proj',
  cols: 80,
  rows: 24,
  status: 'running',
  save_history: true,
  created_at: '2026-11-20T00:00:00Z',
  ...overrides,
});

describe('terminals API helpers', () => {
  it('delegates REST helpers to ApiClient', async () => {
    const t1 = makeTerminal('t1');
    const api = {
      listTerminals: vi.fn(async () => [t1]),
      createTerminal: vi.fn(async () => t1),
      updateTerminal: vi.fn(async () => ({ ...t1, title: 'Renamed' })),
      deleteTerminal: vi.fn(async () => undefined),
    } as unknown as ApiClient;

    expect(await listTerminals(api, 'proj-1')).toEqual([t1]);
    expect(api.listTerminals).toHaveBeenCalledWith('proj-1');

    expect(await createTerminal(api, 'proj-1', { cols: 100, rows: 30 })).toEqual(t1);
    expect(api.createTerminal).toHaveBeenCalledWith('proj-1', { cols: 100, rows: 30 });

    const renamed = await renameTerminal(api, 't1', { title: 'Renamed' });
    expect(renamed.title).toBe('Renamed');
    expect(api.updateTerminal).toHaveBeenCalledWith('t1', { title: 'Renamed' });

    await deleteTerminal(api, 't1');
    expect(api.deleteTerminal).toHaveBeenCalledWith('t1');
  });

  it('opens a terminal WebSocket with mahcode.v1 protocol', () => {
    const fakeSocket = {} as VirtualSocket;
    const transport = {
      kind: 'direct',
      request: vi.fn(),
      openSocket: vi.fn(() => fakeSocket),
    } as unknown as Transport;

    const ws = openTerminalSocket(transport, 'term/1');
    expect(ws).toBe(fakeSocket);
    expect(transport.openSocket).toHaveBeenCalledWith('/api/terminals/term%2F1/ws', ['mahcode.v1']);
  });

  it('parses running and exited terminal statuses', () => {
    expect(isTerminalExited('running')).toBe(false);
    expect(isTerminalExited({ state: 'running' })).toBe(false);
    expect(isTerminalExited({ status: 'running' })).toBe(false);
    expect(isTerminalExited('exited')).toBe(true);
    expect(isTerminalExited({ exited: { code: 0 } })).toBe(true);
    expect(terminalExitCode({ exited: { code: 0 } })).toBe(0);
    expect(terminalExitCode({ state: 'exited', code: 137 })).toBe(137);
    expect(terminalExitCode('running')).toBeNull();
  });
});

describe('useProjectTerminals state helpers', () => {
  it('resolves active terminal id safely', () => {
    const list = [makeTerminal('a'), makeTerminal('b')];
    expect(resolveActiveTerminalId([], 'a')).toBeNull();
    expect(resolveActiveTerminalId(list, null)).toBe('a');
    expect(resolveActiveTerminalId(list, 'missing')).toBe('a');
    expect(resolveActiveTerminalId(list, 'b')).toBe('b');
  });

  it('upserts terminal records in place or appends', () => {
    const list = [makeTerminal('a'), makeTerminal('b')];
    expect(upsertTerminal(list, makeTerminal('b', { title: 'Updated' }))).toEqual([
      makeTerminal('a'),
      makeTerminal('b', { title: 'Updated' }),
    ]);
    expect(upsertTerminal(list, makeTerminal('c'))).toHaveLength(3);
  });

  it('removes a terminal and selects an adjacent fallback', () => {
    const list = [makeTerminal('a'), makeTerminal('b'), makeTerminal('c')];
    expect(removeTerminalAndSelect(list, 'b', 'b')).toEqual({
      terminals: [makeTerminal('a'), makeTerminal('c')],
      activeTerminalId: 'c',
    });
    expect(removeTerminalAndSelect(list, 'c', 'c')).toEqual({
      terminals: [makeTerminal('a'), makeTerminal('b')],
      activeTerminalId: 'b',
    });
    expect(removeTerminalAndSelect(list, 'a', 'c')).toEqual({
      terminals: [makeTerminal('b'), makeTerminal('c')],
      activeTerminalId: 'c',
    });
    expect(removeTerminalAndSelect([makeTerminal('a')], 'a', 'a')).toEqual({
      terminals: [],
      activeTerminalId: null,
    });
  });

  it('detects Ctrl+` and Cmd+J toggle shortcuts', () => {
    expect(
      isTerminalToggleShortcut({ key: '`', code: 'Backquote', ctrlKey: true, metaKey: false, altKey: false }),
    ).toBe(true);
    expect(
      isTerminalToggleShortcut({ key: 'j', ctrlKey: false, metaKey: true, altKey: false }),
    ).toBe(true);
    expect(
      isTerminalToggleShortcut({ key: 'J', ctrlKey: false, metaKey: true, altKey: false }),
    ).toBe(true);
    expect(
      isTerminalToggleShortcut({ key: 'j', ctrlKey: true, metaKey: false, altKey: false }),
    ).toBe(false);
    expect(
      isTerminalToggleShortcut({ key: '`', ctrlKey: true, metaKey: false, altKey: true }),
    ).toBe(false);
  });

  it('detects Cmd+1..Cmd+9 summon shortcuts', () => {
    expect(
      terminalSummonIndex({ key: '1', code: 'Digit1', ctrlKey: false, metaKey: true, altKey: false }),
    ).toBe(0);
    expect(
      terminalSummonIndex({ key: '2', code: 'Digit2', ctrlKey: false, metaKey: true, altKey: false }),
    ).toBe(1);
    expect(
      terminalSummonIndex({ key: '0', code: 'Digit0', ctrlKey: false, metaKey: true, altKey: false }),
    ).toBeNull();
    expect(
      terminalSummonIndex({ key: '1', code: 'Digit1', ctrlKey: true, metaKey: true, altKey: false }),
    ).toBeNull();
    expect(
      terminalSummonIndex({ key: '1', code: 'Digit1', ctrlKey: false, metaKey: true, altKey: false, shiftKey: true }),
    ).toBeNull();
  });
});
