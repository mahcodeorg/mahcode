import { describe, expect, it } from 'vitest';
import type { BotView } from '../../api/bots';
import { botCountsText, botRole, botRowStatus, botsCollapsedKey } from './botRowModel';

type StatusInput = Parameters<typeof botRowStatus>[0];
const idle: StatusInput = { status: 'idle', unread: false, attention: null };
const label = (patch: Partial<StatusInput>, managed = 0, compacting = false) =>
  botRowStatus({ ...idle, ...patch }, managed, compacting)?.label ?? null;

describe('botRowStatus', () => {
  it('is silent when idle', () => {
    expect(botRowStatus(idle)).toBeNull();
  });

  it('follows compacting > attention > failed > working > waiting > unread', () => {
    const all: Partial<StatusInput> = { status: 'running', unread: true, attention: 'permission' };
    expect(label(all, 1, true)).toBe('Compacting…');
    expect(label({ ...all, compacting: true }, 1)).toBe('Compacting…');
    expect(label(all, 1)).toBe('Needs permission');
    expect(label({ attention: 'question', status: 'faulted' })).toBe('Needs answer');
    expect(label({ status: 'faulted', unread: true }, 1)).toBe('Failed');
    expect(label({ status: 'running', unread: true }, 1)).toBe('Working');
    expect(label({ unread: true }, 2)).toBe('Waiting');
    expect(label({ unread: true })).toBe('New reply');
  });

  it('colours failures as danger and new replies as success', () => {
    expect(botRowStatus({ ...idle, status: 'faulted' })?.className).toBe('text-danger');
    expect(botRowStatus({ ...idle, unread: true })?.className).toBe('text-success');
  });
});

describe('botRole', () => {
  const instructions = '# Role\n- Plans **work**\nSecond line';
  const role = (description: BotView['description'], text = instructions) =>
    botRole({ description, instructions: text });

  it('prefers the trimmed description', () => {
    expect(role('  Ships builds  ')).toEqual({ text: 'Ships builds', title: 'Ships builds' });
  });

  it('falls back to the first meaningful instruction line', () => {
    for (const description of [undefined, null, '   ']) {
      expect(role(description)).toEqual({ text: 'Plans work', title: 'Role Plans work Second line' });
    }
    expect(role(null, '')).toBeNull();
  });
});

describe('botCountsText', () => {
  it('omits zero counts and pluralises', () => {
    expect(botCountsText({ managed_session_count: 2, schedule_count: 1 })).toBe('2 sessions · 1 schedule');
    expect(botCountsText({ managed_session_count: 0, schedule_count: 3 })).toBe('3 schedules');
    expect(botCountsText({ managed_session_count: 0, schedule_count: 0 })).toBe('');
  });
});

it('keys the collapsed BOTS section apart from project keys', () => {
  expect(botsCollapsedKey('p1')).toBe('bots:p1');
});

it('says a switch summary is summarizing, not compacting', () => {
  expect(botRowStatus({ ...idle, summarizing: true, compacting: true })?.label).toBe('Summarizing');
  expect(botRowStatus({ ...idle, compacting: true })?.label).toBe('Compacting…');
});
