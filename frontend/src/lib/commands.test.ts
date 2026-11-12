import { describe, expect, it } from 'vitest';
import { resolveSelection, acceptOnEnter, COMMAND_CATALOG, filterCommands, parseSlashCommand, parseWatchdogArg, suggestionQuery } from './commands';

const names = (list: { command: string }[]) => list.map((s) => s.command);

describe('filterCommands', () => {
  it('returns the whole catalog in TUI order for an empty query', () => {
    expect(names(filterCommands(''))).toEqual(names([...COMMAND_CATALOG]));
    expect(filterCommands('')[0]?.command).toBe('/model');
  });

  it('prefix-matches commands and aliases case-insensitively', () => {
    expect(names(filterCommands('RE'))).toEqual(['/rename', '/refresh-models']);
    expect(names(filterCommands('models'))).toEqual(['/model']);
    expect(names(filterCommands('quit'))).toEqual(['/exit']);
    expect(names(filterCommands('refresh-p'))).toEqual(['/refresh-models']);
  });

  it('falls back to substring matching when nothing has the prefix', () => {
    expect(names(filterCommands('ion'))).toEqual(['/sessions', '/delete']);
    expect(filterCommands('zzz')).toEqual([]);
  });
});

describe('suggestionQuery', () => {
  it('is active only for a single slash word', () => {
    expect(suggestionQuery('/')).toBe('');
    expect(suggestionQuery('/wat')).toBe('wat');
    expect(suggestionQuery('/watchdog ')).toBeNull();
    expect(suggestionQuery('hello /x')).toBeNull();
  });
});

describe('parseSlashCommand', () => {
  it('resolves aliases to canonical names and keeps arguments', () => {
    expect(parseSlashCommand('/models')).toMatchObject({ kind: 'command', name: 'model', arg: '' });
    expect(parseSlashCommand('/delete-session')).toMatchObject({ name: 'delete' });
    expect(parseSlashCommand('/refresh-providers')).toMatchObject({ name: 'refresh-models' });
    expect(parseSlashCommand('/quit')).toMatchObject({ name: 'exit' });
    expect(parseSlashCommand('  /rename  My  Title ')).toMatchObject({ name: 'rename', arg: 'My  Title' });
    expect(parseSlashCommand('/watchdog on')).toMatchObject({ name: 'watchdog', arg: 'on' });
  });

  it('treats paths and plain text as messages', () => {
    expect(parseSlashCommand('/Users/me/file.rs is broken')).toBeNull();
    expect(parseSlashCommand('/tmp/x')).toBeNull();
    expect(parseSlashCommand('/')).toBeNull();
    expect(parseSlashCommand('hello')).toBeNull();
    expect(parseSlashCommand('/a.b')).toBeNull();
  });

  it('flags unknown keyword commands instead of sending them', () => {
    expect(parseSlashCommand('/frobnicate now')).toEqual({ kind: 'unknown', raw: '/frobnicate now' });
  });
});

describe('enter behavior', () => {
  it('prefills only /watchdog', () => {
    const prefills = COMMAND_CATALOG.filter((s) => 'prefill' in acceptOnEnter(s)).map((s) => s.command);
    expect(prefills).toEqual(['/watchdog']);
    expect(acceptOnEnter(COMMAND_CATALOG.find((s) => s.command === '/watchdog')!)).toEqual({ prefill: '/watchdog ' });
    expect(acceptOnEnter(COMMAND_CATALOG[0]!)).toEqual({ execute: '/model' });
  });

  it('parses watchdog options strictly', () => {
    expect(parseWatchdogArg('on')).toBe(true);
    expect(parseWatchdogArg('off')).toBe(false);
    expect(parseWatchdogArg('')).toBeNull();
    expect(parseWatchdogArg('toggle')).toBeNull();
  });
});

describe('resolveSelection (regression: Enter must never run a stale row such as /delete)', () => {
  it('resets to the top match whenever the query changes', () => {
    const deleteRow = filterCommands('').findIndex((s) => s.command === '/delete');
    const stale = { query: '', index: deleteRow };
    expect(resolveSelection(stale, '', 11)).toBe(deleteRow);
    const compact = filterCommands('compact');
    const index = resolveSelection(stale, 'compact', compact.length);
    expect(compact[index]?.command).toBe('/compact');
  });

  it('clamps to the list and handles empty lists', () => {
    expect(resolveSelection({ query: 'm', index: 9 }, 'm', 2)).toBe(1);
    expect(resolveSelection({ query: 'm', index: -3 }, 'm', 2)).toBe(0);
    expect(resolveSelection({ query: 'zz', index: 4 }, 'zz', 0)).toBe(0);
  });

  it('every typed command name selects itself on Enter', () => {
    for (const s of COMMAND_CATALOG) {
      const query = s.command.slice(1);
      const matches = filterCommands(query);
      expect(matches[resolveSelection({ query: null, index: 4 }, query, matches.length)]?.command).toBe(s.command);
    }
  });
});
