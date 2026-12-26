import { describe, expect, it } from 'vitest';
import type { BotView } from '../../api/bots';
import type { QuotaBlockInfo } from '../../api/types';
import { botCountsText, botRole, botRowStatus, botsCollapsedKey } from './botRowModel';
import { botStatusDot, botStatusLabel } from './botVisuals';

type StatusInput = Parameters<typeof botRowStatus>[0];
const idle: StatusInput = { status: 'idle', unread: false, attention: null };
const label = (patch: Partial<StatusInput>, managed = 0, compacting = false) =>
  botRowStatus({ ...idle, ...patch }, managed, compacting)?.label ?? null;

describe('botRowStatus', () => {
  it('is silent when idle', () => {
    expect(botRowStatus(idle)).toBeNull();
  });

  it('follows compacting > attention > failed > working > waiting > unread > compacted_since_read', () => {
    const all: Partial<StatusInput> = {
      status: 'running',
      unread: true,
      compacted_since_read: true,
      attention: 'permission',
    };
    expect(label(all, 1, true)).toBe('Compacting…');
    expect(label({ ...all, compacting: true }, 1)).toBe('Compacting…');
    expect(label(all, 1)).toBe('Needs permission');
    expect(label({ attention: 'question', status: 'faulted', compacted_since_read: true })).toBe('Needs answer');
    expect(label({ status: 'faulted', unread: true, compacted_since_read: true }, 1)).toBe('Failed');
    expect(label({ status: 'running', unread: true, compacted_since_read: true }, 1)).toBe('Working');
    expect(label({ unread: true, compacted_since_read: true }, 2)).toBe('Waiting');
    expect(label({ unread: true, compacted_since_read: true })).toBe('New reply');
    expect(label({ compacted_since_read: true })).toBe('Compacted');
  });

  it('colours failures as danger, new replies as success, and compacted hints as subtle accent', () => {
    expect(botRowStatus({ ...idle, status: 'faulted' })?.className).toBe('text-danger');
    expect(botRowStatus({ ...idle, unread: true })?.className).toBe('text-success');
    expect(botRowStatus({ ...idle, compacted_since_read: true })).toEqual({
      label: 'Compacted',
      className: 'text-accent/80',
    });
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

describe('quota_blocked bot status', () => {
  const quota: QuotaBlockInfo = {
    provider: 'claude',
    provider_label: 'Claude',
    window_label: '5h',
    resets_at: '2026-12-26T17:20:00Z',
    resume_at: '2026-12-26T17:25:00Z',
    raw_message: 'limit reached',
    hit_at: '2026-12-26T16:00:00Z',
    auto_resume_scheduled: true,
    auto_resume_at: '2026-12-26T17:25:00Z',
  };

  it('shows warm amber Quota status instead of red Failed', () => {
    const status = botRowStatus({ ...idle, status: 'faulted', quota_blocked: quota }, 0, false, Date.parse('2026-12-26T16:00:00Z'));
    expect(status?.className).toBe('text-warn');
    expect(status?.label).toMatch(/^Quota · /);
    expect(botStatusDot({ ...idle, status: 'faulted', quota_blocked: quota })).toEqual({
      className: 'bg-warn',
      label: 'Quota limit',
    });
    expect(botStatusLabel({ ...idle, status: 'faulted', quota_blocked: quota })).toBe('quota limit');
  });

  it('falls back to Quota limit when no reset time is known', () => {
    const unknownQuota: QuotaBlockInfo = { ...quota, resets_at: null, resume_at: null };
    expect(botRowStatus({ ...idle, status: 'faulted', quota_blocked: unknownQuota })).toEqual({
      label: 'Quota limit',
      className: 'text-warn',
    });
  });

  it('keeps idle bots without quota_blocked untouched and prioritizes working/attention', () => {
    expect(botRowStatus(idle)).toBeNull();
    expect(botRowStatus({ ...idle, status: 'running', quota_blocked: quota })?.label).toBe('Working');
    expect(botRowStatus({ ...idle, attention: 'permission', quota_blocked: quota })?.label).toBe('Needs permission');
  });
});
