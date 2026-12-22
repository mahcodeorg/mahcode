import { describe, expect, it } from 'vitest';
import {
  BOT_AVATAR_COLS,
  BOT_AVATAR_COUNT,
  BOT_AVATAR_ROWS,
  BOT_AVATARS_PER_SHEET,
  botActivityBorderClass,
  botActivityState,
  botAvatarNotice,
  botAvatarStyle,
  botStatusDot,
  botStatusLabel,
  countRunningManagedSessions,
  parseBotAvatarIndex,
} from './botVisuals';

describe('botVisuals sprite helpers', () => {
  it('exposes dual 10x10 sprite sheet constants', () => {
    expect(BOT_AVATARS_PER_SHEET).toBe(100);
    expect(BOT_AVATAR_COUNT).toBe(200);
    expect(BOT_AVATAR_COLS).toBe(10);
    expect(BOT_AVATAR_ROWS).toBe(10);
  });

  it('parses avatar:<n>, bare integers, legacy names, and falls back to 0', () => {
    expect(parseBotAvatarIndex('avatar:0')).toBe(0);
    expect(parseBotAvatarIndex('avatar:42')).toBe(42);
    expect(parseBotAvatarIndex('avatar:99')).toBe(99);
    expect(parseBotAvatarIndex('avatar:100')).toBe(100);
    expect(parseBotAvatarIndex('avatar:142')).toBe(142);
    expect(parseBotAvatarIndex('avatar:199')).toBe(199);
    expect(parseBotAvatarIndex('0')).toBe(0);
    expect(parseBotAvatarIndex('7')).toBe(7);
    expect(parseBotAvatarIndex('99')).toBe(99);
    expect(parseBotAvatarIndex('100')).toBe(100);
    expect(parseBotAvatarIndex('199')).toBe(199);

    expect(parseBotAvatarIndex('bot')).toBe(0);
    expect(parseBotAvatarIndex('rocket')).toBe(3);
    expect(parseBotAvatarIndex('broom')).toBe(6);
    expect(parseBotAvatarIndex('shield')).toBe(1);
    expect(parseBotAvatarIndex('spark')).toBe(11);
    expect(parseBotAvatarIndex('wrench')).toBe(17);
    expect(parseBotAvatarIndex('eye')).toBe(21);
    expect(parseBotAvatarIndex('brain')).toBe(31);

    expect(parseBotAvatarIndex('avatar:-1')).toBe(0);
    expect(parseBotAvatarIndex('avatar:200')).toBe(0);
    expect(parseBotAvatarIndex('200')).toBe(0);
    expect(parseBotAvatarIndex('avatar:abc')).toBe(0);
    expect(parseBotAvatarIndex('unknown')).toBe(0);
    expect(parseBotAvatarIndex('')).toBe(0);
  });

  it('computes exact CSS sprite backgroundPosition percentages for both sheets', () => {
    const first = botAvatarStyle('avatar:0');
    expect(first.backgroundSize).toBe('1000% 1000%');
    expect(first.backgroundPosition).toBe('0% 0%');
    expect(first.backgroundRepeat).toBe('no-repeat');
    expect(first.backgroundImage).toMatch(/^url\(.+\)$/);

    const last = botAvatarStyle('avatar:99');
    expect(last.backgroundPosition).toBe('100% 100%');
    expect(last.backgroundImage).toBe(first.backgroundImage);

    const fortyTwo = botAvatarStyle('avatar:42');
    expect(fortyTwo.backgroundPosition).toBe(`${(2 / 9) * 100}% ${(4 / 9) * 100}%`);

    const rocket = botAvatarStyle('rocket');
    expect(rocket.backgroundPosition).toBe(`${(3 / 9) * 100}% 0%`);

    const cyberFirst = botAvatarStyle('avatar:100');
    expect(cyberFirst.backgroundSize).toBe('1000% 1000%');
    expect(cyberFirst.backgroundPosition).toBe('0% 0%');
    expect(cyberFirst.backgroundRepeat).toBe('no-repeat');
    expect(cyberFirst.backgroundImage).toMatch(/^url\(.+\)$/);
    expect(cyberFirst.backgroundImage).not.toBe(first.backgroundImage);

    const cyber142 = botAvatarStyle('avatar:142');
    expect(cyber142.backgroundPosition).toBe(`${(2 / 9) * 100}% ${(4 / 9) * 100}%`);
    expect(cyber142.backgroundImage).toBe(cyberFirst.backgroundImage);

    const cyberLast = botAvatarStyle('avatar:199');
    expect(cyberLast.backgroundPosition).toBe('100% 100%');
    expect(cyberLast.backgroundImage).toBe(cyberFirst.backgroundImage);

    const outOfRange = botAvatarStyle('avatar:200');
    expect(outOfRange.backgroundImage).toBe(first.backgroundImage);
    expect(outOfRange.backgroundPosition).toBe('0% 0%');
  });
});

describe('botVisuals activity state helpers', () => {
  it('counts only non-archived running managed sessions', () => {
    expect(countRunningManagedSessions([])).toBe(0);
    expect(
      countRunningManagedSessions([
        { status: 'running', archived_at: null },
        { status: 'idle', archived_at: null },
        { status: 'running', archived_at: '2026-12-22T12:00:00Z' },
        { status: 'faulted', archived_at: null },
        { status: 'running', archived_at: undefined },
      ]),
    ).toBe(2);
  });

  it('derives idle, waiting, and running activity states', () => {
    expect(botActivityState({ status: 'idle' }, 0)).toBe('idle');
    expect(botActivityState({ status: 'idle' }, 2)).toBe('waiting');
    expect(botActivityState({ status: 'running' }, 0)).toBe('running');
    expect(botActivityState({ status: 'running' }, 2)).toBe('running');
    expect(botActivityState({ status: 'faulted' }, 1)).toBe('waiting');
  });

  it('maps activity states to border classes', () => {
    expect(botActivityBorderClass('idle')).toBeNull();
    expect(botActivityBorderClass('waiting')).toBe('bot-border-waiting');
    expect(botActivityBorderClass('running')).toBe('bot-border-active');
  });

  it('reports waiting dot and labels when managed sessions are running', () => {
    const idleBot = { status: 'idle' as const, unread: false, attention: null };
    expect(botStatusDot(idleBot, 0)).toBeNull();
    expect(botStatusLabel(idleBot, 0)).toBe('idle');

    expect(botStatusDot(idleBot, 1)?.label).toBe('Waiting on 1 session');
    expect(botStatusLabel(idleBot, 1)).toBe('waiting on 1 session');

    expect(botStatusDot(idleBot, 3)?.label).toBe('Waiting on 3 sessions');
    expect(botStatusLabel(idleBot, 3)).toBe('waiting on 3 sessions');

    const runningBot = { status: 'running' as const, unread: false, attention: null };
    expect(botStatusDot(runningBot, 2)?.label).toBe('Working');
    expect(botStatusLabel(runningBot, 2)).toBe('working');

    const attentionBot = { status: 'idle' as const, unread: false, attention: 'permission' as const };
    expect(botStatusDot(attentionBot, 2)?.label).toBe('Needs permission');
    expect(botStatusLabel(attentionBot, 2)).toBe('needs permission');
  });
});

describe('botVisuals activity and compacting state', () => {
  it('prioritizes compacting > waiting > running > idle', () => {
    expect(botActivityState({ status: 'idle', attention: null }, 0, false)).toBe('idle');
    expect(botActivityState({ status: 'running', attention: null }, 0, false)).toBe('running');
    expect(botActivityState({ status: 'running', attention: 'permission' }, 0, false)).toBe('waiting');
    expect(botActivityState({ status: 'running', attention: 'permission' }, 0, true)).toBe('compacting');
    expect(botActivityState({ status: 'idle', attention: null }, 0, true)).toBe('compacting');
  });

  it('returns distinct compacting dot and label', () => {
    expect(botStatusLabel({ status: 'idle', unread: false, attention: null }, 0, true)).toBe('Compacting…');
    expect(botStatusLabel({ status: 'running', unread: false, attention: 'question' }, 0, true)).toBe('Compacting…');
    expect(botStatusDot({ status: 'running', unread: false, attention: null }, 0, true)).toEqual({
      className: 'bg-accent',
      label: 'Compacting…',
      compacting: true,
    });
  });

  it('derives unread/attention pulse notice only when not running or compacting', () => {
    expect(botAvatarNotice({ status: 'idle', unread: false, attention: null }, false)).toBeNull();
    expect(botAvatarNotice({ status: 'idle', unread: true, attention: null }, false)).toBe('unread');
    expect(botAvatarNotice({ status: 'idle', unread: false, attention: 'question' }, false)).toBe('attention');
    expect(botAvatarNotice({ status: 'idle', unread: true, attention: 'permission' }, false)).toBe('attention');
    expect(botAvatarNotice({ status: 'running', unread: true, attention: 'question' }, false)).toBeNull();
    expect(botAvatarNotice({ status: 'idle', unread: true, attention: 'question' }, true)).toBeNull();

    expect(botStatusDot({ status: 'idle', unread: true, attention: null }, 0, false)).toEqual({
      className: 'bg-success pulse-dot',
      label: 'Unread reply',
    });
    expect(botStatusDot({ status: 'idle', unread: false, attention: 'permission' }, 0, false)).toEqual({
      className: 'bg-warn pulse-dot',
      label: 'Needs permission',
    });
    expect(botStatusDot({ status: 'running', unread: false, attention: 'permission' }, 0, false)).toEqual({
      className: 'bg-warn',
      label: 'Needs permission',
    });
  });
});
