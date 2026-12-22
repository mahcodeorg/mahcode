import { describe, expect, it } from 'vitest';
import {
  BOT_AVATAR_COLS,
  BOT_AVATAR_COUNT,
  BOT_AVATAR_ROWS,
  botAvatarStyle,
  parseBotAvatarIndex,
} from './botVisuals';

describe('botVisuals sprite helpers', () => {
  it('exposes 10x10 sprite sheet constants', () => {
    expect(BOT_AVATAR_COUNT).toBe(100);
    expect(BOT_AVATAR_COLS).toBe(10);
    expect(BOT_AVATAR_ROWS).toBe(10);
  });

  it('parses avatar:<n>, bare integers, legacy names, and falls back to 0', () => {
    expect(parseBotAvatarIndex('avatar:0')).toBe(0);
    expect(parseBotAvatarIndex('avatar:42')).toBe(42);
    expect(parseBotAvatarIndex('avatar:99')).toBe(99);
    expect(parseBotAvatarIndex('0')).toBe(0);
    expect(parseBotAvatarIndex('7')).toBe(7);
    expect(parseBotAvatarIndex('99')).toBe(99);

    expect(parseBotAvatarIndex('bot')).toBe(0);
    expect(parseBotAvatarIndex('rocket')).toBe(3);
    expect(parseBotAvatarIndex('broom')).toBe(6);
    expect(parseBotAvatarIndex('shield')).toBe(1);
    expect(parseBotAvatarIndex('spark')).toBe(11);
    expect(parseBotAvatarIndex('wrench')).toBe(17);
    expect(parseBotAvatarIndex('eye')).toBe(21);
    expect(parseBotAvatarIndex('brain')).toBe(31);

    expect(parseBotAvatarIndex('avatar:-1')).toBe(0);
    expect(parseBotAvatarIndex('avatar:100')).toBe(0);
    expect(parseBotAvatarIndex('100')).toBe(0);
    expect(parseBotAvatarIndex('avatar:abc')).toBe(0);
    expect(parseBotAvatarIndex('unknown')).toBe(0);
    expect(parseBotAvatarIndex('')).toBe(0);
  });

  it('computes exact CSS sprite backgroundPosition percentages', () => {
    const first = botAvatarStyle('avatar:0');
    expect(first.backgroundSize).toBe('1000% 1000%');
    expect(first.backgroundPosition).toBe('0% 0%');
    expect(first.backgroundRepeat).toBe('no-repeat');
    expect(first.backgroundImage).toMatch(/^url\(.+\)$/);

    const last = botAvatarStyle('avatar:99');
    expect(last.backgroundPosition).toBe('100% 100%');

    const fortyTwo = botAvatarStyle('avatar:42');
    expect(fortyTwo.backgroundPosition).toBe(`${(2 / 9) * 100}% ${(4 / 9) * 100}%`);

    const rocket = botAvatarStyle('rocket');
    expect(rocket.backgroundPosition).toBe(`${(3 / 9) * 100}% 0%`);
  });
});
